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
    anchor_y: Option<f64>,
    requested_size: Option<tauri::PhysicalSize<u32>>,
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
        self.anchor_y = request
            .anchor_y
            .filter(|y| y.is_finite() && *y > 0.)
            .map(|y| y * scale);
        self.interactive = request
            .interactive
            .iter()
            .map(|r| r.scaled(scale))
            .collect();
        Ok(())
    }

    fn pointer(&mut self, x: f64, y: f64, covered: bool) -> (Option<bool>, Option<bool>) {
        // 只有角色露在最上面的像素能触发按钮、单击和拖动。书、输入框和独立按钮优先。
        let control = self.interactive.iter().any(|rect| rect.contains(x, y));
        let hovered = !self.passthrough
            && !covered
            && !control
            && self.pet.as_ref().is_some_and(|pet| pet.contains(x, y));
        let ignored = self.passthrough || covered || (!hovered && !control);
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

    // 落点独立于点击蒙版。下沉时可能整帧透明，探头时也不能把手指当成脚底。
    fn feet(&self) -> Option<f64> {
        let mask = self.pet.as_ref()?;
        if let Some(y) = self.anchor_y {
            return Some(y);
        }
        // 兼容仍按最后一条可见扫描线上报的旧界面。
        let last = mask.rows.iter().rposition(|row| !row.is_empty())?;
        Some(mask.rect.y + mask.rect.height * (last + 1) as f64 / mask.image_height as f64)
    }
}

pub(crate) fn pet_feet(app: &AppHandle, require_hover: bool) -> Option<f64> {
    let state = app.state::<PetHitTestState>();
    let layout = state.0.read().ok()?;
    if require_hover && (layout.passthrough || !layout.pet_hovered) {
        return None;
    }
    layout.feet()
}

// 鼠标落在角色、气泡、魔法书按钮上时都应能够稳稳点中它。
pub(super) fn holding_pet(app: &AppHandle) -> bool {
    let state = app.state::<PetHitTestState>();
    state
        .0
        .read()
        .map_or(true, |layout| !layout.passthrough && !layout.cursor_ignored)
}

#[cfg(all(test, windows, feature = "desktop-smoke"))]
pub(crate) fn smoke_hits(app: &AppHandle, points: &[[f64; 2]]) -> Vec<bool> {
    let state = app.state::<PetHitTestState>();
    let layout = state.0.read().unwrap();
    points
        .iter()
        .map(|[x, y]| layout.accepts_pointer(*x, *y))
        .collect()
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutRequest {
    scale_factor: f64,
    anchor_y: Option<f64>,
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

fn origin_for_size(
    old_position: tauri::PhysicalPosition<i32>,
    old: tauri::PhysicalSize<u32>,
    new: tauri::PhysicalSize<u32>,
) -> tauri::PhysicalPosition<i32> {
    // 偶数和奇数宽度切换时，取整顺序与存盘和拖动使用的底边中心一致。
    tauri::PhysicalPosition::new(
        old_position.x + (old.width / 2) as i32 - (new.width / 2) as i32,
        old_position.y + old.height as i32 - new.height as i32,
    )
}

fn resize_preserving_bottom_center(
    window: &tauri::WebviewWindow,
    old_size: tauri::PhysicalSize<u32>,
    new_size: tauri::PhysicalSize<u32>,
) -> Result<(), String> {
    let old_position = window.outer_position().map_err(|error| error.to_string())?;
    let new_position = origin_for_size(old_position, old_size, new_size);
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
                new_size.width as i32,
                new_size.height as i32,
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
            .set_size(new_size)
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

fn window_width(request: &LayoutRequest, scale: f64) -> u32 {
    // 普通窗口宽 320，挥杖时的透明画布最多放大至 150%。只按整张画布扩展，不能跟随每帧轮廓变化。
    let width = request.pet.as_ref().map_or(320., |pet| pet.rect.width);
    (width.clamp(320., 480.) * scale).ceil() as u32
}

pub fn update_layout(app: &AppHandle, request: LayoutRequest) -> Result<(), String> {
    let scale = request.scale_factor.clamp(0.1, 10.0);
    let desired = tauri::PhysicalSize::new(
        window_width(&request, scale),
        window_height(request.content_height, scale),
    );
    let visible_height = (request.content_height.clamp(1.0, 760.0) * scale).ceil() as u32;
    let state = app.state::<PetHitTestState>();
    let check_size = {
        let mut layout = state.0.write().map_err(|_| "命中测试状态不可用")?;
        layout.apply(request, scale)?;
        layout.requested_size != Some(desired)
    };

    let window = app
        .get_webview_window("pet")
        .ok_or_else(|| "找不到桌宠窗口".to_string())?;
    if check_size {
        let size = window.outer_size().map_err(|error| error.to_string())?;
        // 只向外扩展，不在气泡或施法结束时反复缩放。多出的透明区继续穿透。
        if desired.height > size.height.saturating_add(2)
            || desired.width > size.width.saturating_add(2)
        {
            let next = tauri::PhysicalSize::new(
                desired.width.max(size.width),
                desired.height.max(size.height),
            );
            resize_preserving_bottom_center(&window, size, next)?;
        }
        if let Ok(mut layout) = state.0.write() {
            layout.requested_size = Some(desired);
        }
    }
    crate::action_book::update_height(app, visible_height);
    refresh_pointer(app);
    Ok(())
}

pub(super) fn refresh_pointer(app: &AppHandle) {
    // 验收窗口使用 smoke_control_point 注入坐标。真实鼠标即使落在隐藏窗口上也不能误停滑行。
    #[cfg(all(test, windows, feature = "desktop-smoke"))]
    if app
        .get_webview_window("pet")
        .is_some_and(|w| !w.is_visible().unwrap_or(false))
    {
        update_mouse_position(app, -1_000_000, -1_000_000);
        return;
    }
    // 光标不动时，帽子、法杖和身体也可能从光标下离开或经过。
    #[cfg(windows)]
    {
        let mut point = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
        if unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut point) } != 0 {
            update_mouse_position(app, point.x, point.y);
        }
    }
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

/// 鼠标移动和可见轮廓变化共用同一次命中判断，状态未变化时不发送 IPC。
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

    let covered = crate::pet_controls::pointer(app, screen_x, screen_y);
    let (ignore, hover) = match app.state::<PetHitTestState>().0.write() {
        Ok(mut layout) => layout.pointer(point.x as f64, point.y as f64, covered),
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
            anchor_y: None,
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
        assert_eq!(state.pointer(20.0, 1.0, false), (None, Some(true)));
        assert_eq!(state.pointer(20.0, 1.0, false), (None, None));
        assert_eq!(state.pointer(20.0, 1.0, true), (Some(true), Some(false)));
        assert_eq!(state.pointer(20.0, 1.0, false), (Some(false), Some(true)));
        state.passthrough = true;
        state.apply(layout(10.0, None), 2.0).unwrap();
        assert!(!state.accepts_pointer(20.0, 1.0));
        assert!(state.accepts_pointer(30.0, 1.0));
        assert_eq!(state.pointer(30.0, 1.0, false), (Some(true), Some(false)));
        assert!(!state.accepts_pointer(40.0, 1.0));
    }

    #[test]
    fn only_exposed_pet_pixels_can_open_controls() {
        let mut state = HitTestLayout::default();
        let mut frame = layout(0., Some(vec![vec![AlphaRun { start: 0, end: 2 }]]));
        frame.interactive.push(Rect {
            x: 0.,
            y: 0.,
            width: 3.,
            height: 10.,
        });
        state.apply(frame, 1.).unwrap();
        assert_eq!(state.pointer(1., 1., false), (None, None));
        assert_eq!(state.pointer(5., 1., false), (None, Some(true)));
        assert_eq!(state.pointer(1., 1., false), (None, Some(false)));
        assert!(!state.pet_hovered && !state.cursor_ignored);
    }
    #[test]
    fn taskbar_anchor_survives_a_clear_frame_and_ignores_the_fingers() {
        let mut state = HitTestLayout::default();
        let mut frame = layout(0.0, Some(vec![vec![]]));
        frame.anchor_y = Some(8.0);
        state.apply(frame.clone(), 2.0).unwrap();
        assert_eq!(state.feet(), Some(16.0));
        assert!(!state.accepts_pointer(4.0, 17.0));
        frame.pet.as_mut().unwrap().rows = Some(vec![vec![AlphaRun { start: 0, end: 1 }]]);
        state.apply(frame, 2.0).unwrap();
        assert_eq!(state.feet(), Some(16.0));
        assert!(state.accepts_pointer(4.0, 17.0));
        assert!(!state.accepts_pointer(12.0, 17.0));
    }

    #[test]
    fn spell_expands_around_the_feet_at_high_dpi() {
        let mut frame = layout(0., None);
        assert_eq!(window_width(&frame, 1.25), 400);
        frame.pet.as_mut().unwrap().rect.width = 480.;
        assert_eq!(window_width(&frame, 1.25), 600);
        frame.pet.as_mut().unwrap().rect.width = 1024.;
        assert_eq!(window_width(&frame, 1.5), 720);
        let origin = tauri::PhysicalPosition::new(-710, -360);
        let small = tauri::PhysicalSize::new(401, 313);
        let large = tauri::PhysicalSize::new(600, 536);
        let expanded = origin_for_size(origin, small, large);
        assert_eq!((expanded.x + 300, expanded.y + 536), (-510, -47));
        assert_eq!(origin_for_size(expanded, large, small), origin);
    }

    #[test]
    fn high_dpi_keeps_the_full_bubble() {
        assert_eq!(window_height(600.0, 2.0), 1200);
        assert_eq!(window_height(100.0, 1.5), 345);
        assert_eq!(window_height(900.0, 1.0), 760);
    }

    #[test]
    fn a_stationary_pointer_tracks_the_current_frame_and_ignores_clear_rows() {
        let mut state = HitTestLayout::default();
        let mut standing = layout(5.0, Some(vec![vec![AlphaRun { start: 1, end: 2 }]]));
        standing.interactive.push(Rect {
            x: 2.0,
            y: 0.0,
            width: 2.0,
            height: 4.0,
        });
        state.apply(standing.clone(), 2.0).unwrap();
        assert_eq!(state.pointer(25.0, 3.0, false), (None, Some(true)));
        let mut sitting = standing.clone();
        let mask = sitting.pet.as_mut().unwrap();
        mask.image_height = 4;
        mask.rows = Some(vec![
            vec![],
            vec![],
            vec![AlphaRun { start: 0, end: 2 }],
            vec![],
        ]);
        state.apply(sitting, 2.0).unwrap();
        assert_eq!(state.feet(), Some(15.0));
        assert_eq!(state.pointer(25.0, 3.0, false), (Some(true), Some(false)));
        assert!(!state.accepts_pointer(25.0, 3.0));
        assert!(state.accepts_pointer(25.0, 12.0));
        assert!(state.accepts_pointer(5.0, 3.0));
        state.apply(standing, 2.0).unwrap();
        assert_eq!(state.pointer(25.0, 3.0, false), (Some(false), Some(true)));
    }
}
