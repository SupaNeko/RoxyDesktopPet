use std::sync::RwLock;

use serde::Deserialize;
use tauri::{AppHandle, Emitter, Manager};

#[derive(Default)]
pub struct PetHitTestState(RwLock<HitTestLayout>);

#[derive(Default)]
struct HitTestLayout {
    passthrough: bool,
    cursor_ignored: bool,
    pet_hovered: bool,
    interactive: Vec<Rect>,
    pet: Option<PetMask>,
}

impl HitTestLayout {
    fn apply(&mut self, request: LayoutRequest, scale: f64) -> Result<(), String> {
        // 同一张立绘变更位置时复用已有像素区间，不克隆整张蒙版，也不覆盖鼠标钩子刚更新的状态。
        self.pet = match request.pet {
            None => None,
            Some(pet) => {
                if pet.image_width == 0 || pet.image_height == 0 {
                    return Err("桌宠立绘尺寸无效".into());
                }
                let rows = match pet.rows {
                    Some(rows) if rows.len() == pet.image_height as usize => rows,
                    Some(_) => return Err("立绘蒙版高度不符".into()),
                    None => {
                        let current = self
                            .pet
                            .as_mut()
                            .filter(|p| {
                                p.image_width == pet.image_width
                                    && p.image_height == pet.image_height
                            })
                            .ok_or("缺少立绘蒙版")?;
                        std::mem::take(&mut current.rows)
                    }
                };
                Some(PetMask {
                    rect: pet.rect.scaled(scale),
                    image_width: pet.image_width,
                    image_height: pet.image_height,
                    rows,
                })
            }
        };
        self.interactive = request
            .interactive
            .iter()
            .map(|r| r.scaled(scale))
            .collect();
        Ok(())
    }

    fn pointer(&mut self, x: f64, y: f64) -> (Option<bool>, Option<bool>) {
        let hovered = !self.passthrough && self.pet.as_ref().is_some_and(|pet| pet.contains(x, y));
        let ignored = self.passthrough
            || (!hovered && !self.interactive.iter().any(|rect| rect.contains(x, y)));
        let changes = (
            (self.cursor_ignored != ignored).then_some(ignored),
            (self.pet_hovered != hovered).then_some(hovered),
        );
        self.cursor_ignored = ignored;
        self.pet_hovered = hovered;
        changes
    }

    fn accepts_pointer(&self, x: f64, y: f64) -> bool {
        self.interactive.iter().any(|rect| rect.contains(x, y))
            || self.pet.as_ref().is_some_and(|pet| pet.contains(x, y))
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutRequest {
    scale_factor: f64,
    interactive: Vec<Rect>,
    pet: Option<PetMaskRequest>,
    content_height: f64,
}

#[derive(Clone, Deserialize)]
pub struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PetMaskRequest {
    rect: Rect,
    image_width: u32,
    image_height: u32,
    rows: Option<Vec<Vec<AlphaRun>>>,
}

#[derive(Clone, Deserialize)]
pub struct AlphaRun {
    start: u32,
    end: u32,
}

struct PetMask {
    rect: Rect,
    image_width: u32,
    image_height: u32,
    rows: Vec<Vec<AlphaRun>>,
}

impl Rect {
    fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.width && y < self.y + self.height
    }

    fn scaled(&self, scale: f64) -> Self {
        Self {
            x: self.x * scale,
            y: self.y * scale,
            width: self.width * scale,
            height: self.height * scale,
        }
    }
}

impl PetMask {
    fn contains(&self, x: f64, y: f64) -> bool {
        if !self.rect.contains(x, y) || self.rect.width <= 0.0 || self.rect.height <= 0.0 {
            return false;
        }
        let px = ((x - self.rect.x) * self.image_width as f64 / self.rect.width) as usize;
        let py = ((y - self.rect.y) * self.image_height as f64 / self.rect.height) as usize;
        self.rows.get(py).is_some_and(|runs| {
            runs.iter()
                .any(|run| px >= run.start as usize && px < run.end as usize)
        })
    }
}

fn resize_preserving_bottom_center(
    window: &tauri::WebviewWindow,
    old_size: tauri::PhysicalSize<u32>,
    new_height: u32,
) -> Result<(), String> {
    let old_position = window.outer_position().map_err(|error| error.to_string())?;
    let new_position = tauri::PhysicalPosition::new(
        old_position.x,
        old_position.y + old_size.height as i32 - new_height as i32,
    );
    crate::expect_programmatic_pet_move(new_position);

    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER,
        };

        let hwnd = window.hwnd().map_err(|error| error.to_string())?;
        let changed = unsafe {
            SetWindowPos(
                hwnd.0 as _,
                std::ptr::null_mut(),
                new_position.x,
                new_position.y,
                old_size.width as i32,
                new_height as i32,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOZORDER,
            )
        };
        if changed == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
    }

    #[cfg(not(windows))]
    {
        window
            .set_size(tauri::PhysicalSize::new(old_size.width, new_height))
            .map_err(|error| error.to_string())?;
        window
            .set_position(new_position)
            .map_err(|error| error.to_string())?;
    }

    Ok(())
}

fn window_height(height: f64, scale: f64) -> u32 {
    // 窗口边界按逻辑像素约束后再换算到当前显示器的物理像素。
    (height.clamp(230.0, 760.0) * scale).ceil() as u32
}

pub fn update_layout(app: &AppHandle, request: LayoutRequest) -> Result<(), String> {
    let scale = request.scale_factor.clamp(0.1, 10.0);
    let desired_height = window_height(request.content_height, scale);
    let visible_height = (request.content_height.clamp(1.0, 760.0) * scale).ceil() as u32;
    let state = app.state::<PetHitTestState>();
    state
        .0
        .write()
        .map_err(|_| "命中测试状态不可用")?
        .apply(request, scale)?;

    let window = app
        .get_webview_window("pet")
        .ok_or_else(|| "找不到桌宠窗口".to_string())?;
    let size = window.outer_size().map_err(|error| error.to_string())?;
    // 运行中只增高，不在气泡消失时缩窗，以免窗口底部跳动。透明区仍可穿透。
    if desired_height > size.height.saturating_add(2) {
        resize_preserving_bottom_center(&window, size, desired_height)?;
    }
    crate::action_book::update_height(app, visible_height);
    Ok(())
}

#[tauri::command]
pub fn update_pet_hit_test_layout(app: AppHandle, request: LayoutRequest) -> Result<(), String> {
    update_layout(&app, request)
}

pub fn set_passthrough(app: &AppHandle, enabled: bool) {
    if let Ok(mut layout) = app.state::<PetHitTestState>().0.write() {
        layout.passthrough = enabled;
        layout.cursor_ignored = enabled;
        layout.pet_hovered = false;
    }
    let _ = app.emit("pet-hover-changed", false);
}

/// 只在真实鼠标事件中检查命中区，状态未变化时不发送 IPC。
#[cfg(windows)]
pub fn update_mouse_position(app: &AppHandle, screen_x: i32, screen_y: i32) {
    use windows_sys::Win32::{Foundation::POINT, Graphics::Gdi::ScreenToClient};
    let Some(window) = app.get_webview_window("pet") else {
        return;
    };
    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    let mut point = POINT {
        x: screen_x,
        y: screen_y,
    };
    if unsafe { ScreenToClient(hwnd.0 as _, &mut point) } == 0 {
        return;
    }

    let (ignore, hover) = match app.state::<PetHitTestState>().0.write() {
        Ok(mut layout) => layout.pointer(point.x as f64, point.y as f64),
        Err(_) => return,
    };
    if let Some(value) = ignore {
        if let Err(error) = window.set_ignore_cursor_events(value) {
            log_warn!("切换桌宠鼠标穿透失败：{error}");
        }
    }
    if let Some(value) = hover {
        let _ = app.emit("pet-hover-changed", value);
    }
}

#[cfg(not(windows))]
pub fn update_mouse_position(_: &AppHandle, _: i32, _: i32) {}

/// 判断屏幕坐标是否命中桌宠像素或可交互区域。
/// 供穿透模式下的全局右键菜单做位置过滤，避免全屏任意位置右键都弹菜单。
/// 与 update_mouse_position 不同，这里不受 passthrough 状态影响，只做纯坐标判断。
#[cfg(windows)]
pub fn screen_point_hits_pet(app: &AppHandle, screen_x: i32, screen_y: i32) -> bool {
    use windows_sys::Win32::{Foundation::POINT, Graphics::Gdi::ScreenToClient};
    let Some(window) = app.get_webview_window("pet") else {
        return false;
    };
    let Ok(hwnd) = window.hwnd() else {
        return false;
    };
    let mut point = POINT {
        x: screen_x,
        y: screen_y,
    };
    if unsafe { ScreenToClient(hwnd.0 as _, &mut point) } == 0 {
        return false;
    }
    match app.state::<PetHitTestState>().0.read() {
        Ok(layout) => layout.accepts_pointer(point.x as f64, point.y as f64),
        Err(_) => false,
    }
}

#[cfg(not(windows))]
pub fn screen_point_hits_pet(_: &AppHandle, _: i32, _: i32) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    fn layout(x: f64, rows: Option<Vec<Vec<AlphaRun>>>) -> LayoutRequest {
        LayoutRequest {
            scale_factor: 2.0,
            interactive: vec![],
            content_height: 300.0,
            pet: Some(PetMaskRequest {
                rect: Rect {
                    x,
                    y: 0.0,
                    width: 10.0,
                    height: 10.0,
                },
                image_width: 2,
                image_height: 1,
                rows,
            }),
        }
    }

    #[test]
    fn moving_pet_reuses_mask_and_preserves_passthrough() {
        let mut state = HitTestLayout::default();
        assert!(state.apply(layout(5.0, None), 2.0).is_err());
        state
            .apply(
                layout(5.0, Some(vec![vec![AlphaRun { start: 1, end: 2 }]])),
                2.0,
            )
            .unwrap();
        assert!(!state.accepts_pointer(19.0, 1.0));
        assert!(state.accepts_pointer(20.0, 1.0));
        assert_eq!(state.pointer(20.0, 1.0), (None, Some(true)));
        assert_eq!(state.pointer(20.0, 1.0), (None, None));
        state.passthrough = true;
        state.apply(layout(10.0, None), 2.0).unwrap();
        assert!(!state.accepts_pointer(20.0, 1.0));
        assert!(state.accepts_pointer(30.0, 1.0));
        assert_eq!(state.pointer(30.0, 1.0), (Some(true), Some(false)));
        assert!(!state.accepts_pointer(40.0, 1.0));
    }
    #[test]
    fn high_dpi_keeps_the_full_bubble() {
        assert_eq!(window_height(600.0, 2.0), 1200);
        assert_eq!(window_height(100.0, 1.5), 345);
        assert_eq!(window_height(900.0, 1.0), 760);
    }
}
