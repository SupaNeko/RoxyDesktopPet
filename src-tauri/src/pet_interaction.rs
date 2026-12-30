use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, OnceLock,
    },
    time::Duration,
};
use tauri::{
    menu::{Menu, MenuItem},
    AppHandle, Emitter, Manager,
};

#[derive(Default)]
pub struct PetInteractionState {
    passthrough: AtomicBool,
    auto_move: AtomicBool,
    drag: Mutex<DragState>,
}
impl PetInteractionState {
    pub fn new(auto_move: bool) -> Self {
        Self {
            auto_move: AtomicBool::new(auto_move),
            ..Self::default()
        }
    }

    pub fn set_auto_move(&self, enabled: bool) {
        self.auto_move.store(enabled, Ordering::Relaxed);
    }

    pub fn enabled(&self) -> bool {
        self.passthrough.load(Ordering::Relaxed)
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct TaskbarRules {
    above_px: f64,
    overlap_px: f64,
    settle_ms: u64,
    min_depth_px: f64,
}

fn taskbar_rules() -> &'static TaskbarRules {
    #[derive(serde::Deserialize)]
    struct Rules {
        taskbar: TaskbarRules,
    }
    static RULES: OnceLock<TaskbarRules> = OnceLock::new();
    RULES.get_or_init(|| {
        serde_json::from_str::<Rules>(include_str!("../../src/assets/pet/posture.json"))
            .expect("桌宠动作切换配置无效")
            .taskbar
    })
}

// 工作区和鼠标位置都是物理像素。仅在显示器底部有保留区域时吸附，避免误认侧边任务栏。
fn taskbar_offset(feet: i32, bottom: i32, work_bottom: i32, scale: f64) -> Option<i32> {
    let rules = taskbar_rules();
    let offset = work_bottom - feet;
    (work_bottom < bottom
        && f64::from(offset) <= rules.above_px * scale
        && f64::from(offset) >= -rules.overlap_px * scale)
        .then_some(offset)
}

#[derive(Clone, Copy)]
struct PetPlacement {
    center: i32,
    bottom: i32,
    snap: Option<i32>,
}

impl PetPlacement {
    fn moved(&self, center: i32, bottom: i32) -> bool {
        // 气泡撑高窗口时底边和中心不变，双击时系统也可能有少量坐标取整。
        self.center.abs_diff(center) > 2 || self.bottom.abs_diff(bottom) > 2
    }
}

// 快速松开又按下时，由最后一次松手结束整段拖动。旧回调不能移动窗口，也不能漏掉结束通知。
#[derive(Default)]
struct DragState {
    start: Option<PetPlacement>,
    serial: u64,
    notified: bool,
}

impl DragState {
    fn begin(&mut self, start: PetPlacement) -> PetGrab {
        self.start = Some(start);
        self.serial = self.serial.wrapping_add(1);
        PetGrab {
            start,
            serial: self.serial,
        }
    }

    fn moved(&mut self, center: i32, bottom: i32) -> bool {
        if !self.notified && self.start.is_some_and(|p| p.moved(center, bottom)) {
            self.notified = true;
            return true;
        }
        false
    }

    fn finish(&mut self, serial: u64) -> Option<bool> {
        if self.serial != serial {
            return None;
        }
        self.start.take()?;
        Some(std::mem::take(&mut self.notified))
    }
}

pub(crate) struct PetGrab {
    start: PetPlacement,
    serial: u64,
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct PetDrop {
    at_taskbar: bool,
}

// 只有脚底已经贴合上沿，且底部保留区能完整容纳指尖时才允许下沉。
// 始终使用同一台显示器的物理坐标，不能把另一块屏幕或整个虚拟桌面的底边当成遮挡面。
fn supports_peek(feet: i32, bottom: i32, work_bottom: i32, scale: f64) -> bool {
    feet.abs_diff(work_bottom) <= 1
        && f64::from(bottom - work_bottom) >= taskbar_rules().min_depth_px * scale
}

// 锁定脚底所在屏幕的工作区。只许向内走一小步，不能从屏幕边缘跳回窗口宽度以内。
#[derive(Clone, Copy)]
struct GlideLane {
    left: i32,
    right: i32,
}

impl GlideLane {
    fn step(self, x: i32, delta: i32) -> Option<i32> {
        if self.left >= self.right || delta == 0 || delta.unsigned_abs() > 3 {
            return None;
        }
        let next = x.saturating_add(delta);
        if delta < 0 {
            (x > self.left).then_some(next.max(self.left))
        } else {
            (x < self.right).then_some(next.min(self.right))
        }
    }
}

fn placement(
    window: &tauri::WebviewWindow,
    feet_y: f64,
) -> Option<(
    tauri::PhysicalPosition<i32>,
    PetPlacement,
    Option<GlideLane>,
)> {
    let pos = window.outer_position().ok()?;
    let size = window.outer_size().ok()?;
    let center = pos.x + size.width as i32 / 2;
    let feet = pos.y + feet_y.round() as i32;
    // 采样锚点上方的像素。上下拼接的屏幕共用边界时，这个点仍属于人物所在屏幕。
    let monitor = window
        .monitor_from_point(f64::from(center), f64::from(feet - 1))
        .ok()
        .flatten()?;
    let work = monitor.work_area();
    let work_bottom = work.position.y + work.size.height as i32;
    let bottom = monitor.position().y + monitor.size().height as i32;
    let scale = monitor.scale_factor();
    let snap = taskbar_offset(feet, bottom, work_bottom, scale);
    let window_bottom = pos.y + size.height as i32;
    let safe = window_bottom <= bottom
        && supports_peek(
            feet,
            bottom,
            work_bottom,
            scale.max(window.scale_factor().ok()?),
        );
    Some((
        pos,
        PetPlacement {
            center,
            bottom: window_bottom,
            snap,
        },
        safe.then_some(GlideLane {
            left: work.position.x,
            right: work.position.x + work.size.width as i32 - size.width as i32,
        }),
    ))
}

#[tauri::command]
pub fn pet_at_taskbar(window: tauri::WebviewWindow) -> bool {
    window.label() == "pet"
        && crate::native_hit_test::pet_feet(window.app_handle(), false)
            .and_then(|feet| placement(&window, feet))
            .is_some_and(|(_, _, lane)| lane.is_some())
}

#[derive(Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum GlideStep {
    Moved,
    Edge,
    Paused,
    Detached,
}

// 前端负责节奏，原生端只接收至多三个物理像素的水平步幅，逐步重查实际锚点。
#[tauri::command]
pub(super) fn glide_pet(window: tauri::WebviewWindow, delta: i32) -> Result<GlideStep, String> {
    if window.label() != "pet" {
        return Err("当前窗口无权移动桌宠".into());
    }
    if delta == 0 || delta.unsigned_abs() > 3 {
        return Err("任务栏滑行步幅无效".into());
    }
    let app = window.app_handle();
    let state = app.state::<PetInteractionState>();
    if !state.auto_move.load(Ordering::Relaxed)
        || state
            .drag
            .lock()
            .map_err(|_| "拖动状态不可用")?
            .start
            .is_some()
        || crate::native_hit_test::holding_pet(app)
        || crate::pet_controls::is_open(app)
        || app.state::<crate::action_book::ActionBook>().is_open()
        || app
            .get_webview_window("pet-menu")
            .is_some_and(|w| w.is_visible().unwrap_or(false))
        || (!cfg!(all(test, feature = "desktop-smoke")) && !window.is_visible().unwrap_or(false))
    {
        return Ok(GlideStep::Paused);
    }
    let Some((mut pos, _, Some(lane))) =
        crate::native_hit_test::pet_feet(app, false).and_then(|feet| placement(&window, feet))
    else {
        return Ok(GlideStep::Detached);
    };
    let Some(x) = lane.step(pos.x, delta) else {
        return Ok(GlideStep::Edge);
    };
    pos.x = x;
    // 滑行不写入上次手动摆放的位置，也不触发拖动、重置或重新吸附。
    crate::expect_programmatic_pet_move(pos);
    window.set_position(pos).map_err(|e| e.to_string())?;
    crate::native_hit_test::refresh_pointer(app);
    Ok(GlideStep::Moved)
}

// 手选躲藏才会主动贴栏。窗口底边也必须落在同一块屏幕里，不能只检查指尖。
pub(super) fn can_dock(bottom: i32, work_bottom: i32, inset: i32, scale: f64) -> bool {
    inset >= 0
        && work_bottom + inset <= bottom
        && supports_peek(work_bottom, bottom, work_bottom, scale)
}

#[tauri::command]
pub fn dock_pet_for_peek(window: tauri::WebviewWindow) -> Result<(), String> {
    if window.label() != "pet" {
        return Err("当前窗口无权移动桌宠".into());
    }
    let app = window.app_handle();
    let state = app.state::<PetInteractionState>();
    if state.enabled()
        || state
            .drag
            .lock()
            .map_err(|_| "拖动状态不可用")?
            .start
            .is_some()
    {
        return Err("请先松开桌宠并关闭鼠标穿透".into());
    }
    let feet = crate::native_hit_test::pet_feet(app, false).ok_or("还没有取得桌宠的位置")?;
    let (mut position, place, lane) = placement(&window, feet).ok_or("找不到桌宠所在显示器")?;
    if lane.is_some() {
        return Ok(());
    }
    let foot = position.y + feet.round() as i32;
    let monitor = window
        .monitor_from_point(f64::from(place.center), f64::from(foot - 1))
        .ok()
        .flatten()
        .ok_or("找不到桌宠所在显示器")?;
    let work = monitor.work_area();
    let edge = work.position.y + work.size.height as i32;
    let bottom = monitor.position().y + monitor.size().height as i32;
    let scale = monitor
        .scale_factor()
        .max(window.scale_factor().map_err(|e| e.to_string())?);
    if !can_dock(bottom, edge, place.bottom - foot, scale) {
        return Err("当前屏幕底部没有可用的任务栏，请先移动到有底部任务栏的屏幕".into());
    }
    position.y += edge - foot;
    window.set_position(position).map_err(|e| e.to_string())
}

pub(crate) fn press(app: &AppHandle) -> Option<PetGrab> {
    let feet = crate::native_hit_test::pet_feet(app, true)?;
    let start = placement(&app.get_webview_window("pet")?, feet)?.1;
    let state = app.state::<PetInteractionState>();
    let grab = state.drag.lock().ok()?.begin(start);
    Some(grab)
}

// 只在真实拖动的第一条位移消息上中断动画。按下、双击和窗口自动增高均不算拖动。
pub(crate) fn moved(window: &tauri::WebviewWindow, position: tauri::PhysicalPosition<i32>) {
    let state = window.state::<PetInteractionState>();
    let Ok(size) = window.outer_size() else {
        return;
    };
    let Ok(mut drag) = state.drag.lock() else {
        return;
    };
    if drag.moved(
        position.x + size.width as i32 / 2,
        position.y + size.height as i32,
    ) {
        drop(drag);
        let _ = window.emit_to("pet", "pet-dragged", ());
    }
}

pub(crate) fn release(app: AppHandle, grab: PetGrab) {
    // 原生移动循环可能晚于全局松键消息结束。新的拖动开始后，旧的延时任务不能把窗口拉回去。
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(taskbar_rules().settle_ms)).await;
        let Some(window) = app.get_webview_window("pet") else {
            return;
        };
        let state = app.state::<PetInteractionState>();
        let place =
            crate::native_hit_test::pet_feet(&app, false).and_then(|feet| placement(&window, feet));
        let Some(notified) = state
            .drag
            .lock()
            .ok()
            .and_then(|mut drag| drag.finish(grab.serial))
        else {
            return;
        };
        let mut at_taskbar = false;
        if let Some((mut pos, after, _)) = place {
            if !notified && !grab.start.moved(after.center, after.bottom) {
                // 按下时已确认命中桌宠像素。WebView 在原生拖动区不保证收到 click，
                // 以同一对按下、松开且窗口没有实际位移作为单击，切勿触发吸附。
                let _ = window.emit_to("pet", "pet-tapped", ());
                return;
            }
            if let Some(offset) = after.snap {
                pos.y += offset;
                // 这里只对齐松手位置。后续下沉、探头、说话完全不移动窗口。
                if offset == 0 {
                    at_taskbar = true;
                } else if let Err(error) = window.set_position(pos) {
                    log_warn!("桌宠吸附任务栏失败：{error}");
                } else {
                    at_taskbar = true;
                }
            }
        } else if !notified {
            return;
        }
        let _ = window.emit_to("pet", "pet-dropped", PetDrop { at_taskbar });
    });
}

pub fn set(app: &AppHandle, enabled: bool) -> Result<(), String> {
    app.state::<PetInteractionState>()
        .passthrough
        .store(enabled, Ordering::Relaxed);
    crate::native_hit_test::set_passthrough(app, enabled);
    if enabled {
        crate::action_book::close(app);
        crate::pet_controls::dismiss(app);
        // 穿透开启时桌宠窗口收不到右键，需要全局鼠标钩子来弹菜单
        crate::global_input::ensure_hooks();
    }
    let window = app
        .get_webview_window("pet")
        .ok_or_else(|| "找不到桌宠窗口".to_string())?;
    window
        .set_ignore_cursor_events(enabled)
        .map_err(|error| error.to_string())?;
    let _ = app.emit("mouse-passthrough-changed", enabled);
    Ok(())
}
pub fn toggle(app: &AppHandle) -> Result<bool, String> {
    let enabled = !app.state::<PetInteractionState>().enabled();
    set(app, enabled)?;
    Ok(enabled)
}
pub fn show_context_menu(app: &AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("pet")
        .ok_or_else(|| "找不到桌宠窗口".to_string())?;
    let passthrough = MenuItem::with_id(app, "pet_passthrough", "关闭鼠标穿透", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let settings = MenuItem::with_id(app, "pet_settings", "打开设置", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let todos = MenuItem::with_id(app, "pet_todos", "查看待办", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let history = MenuItem::with_id(app, "pet_history", "历史会话", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let menu = Menu::with_items(app, &[&passthrough, &settings, &todos, &history])
        .map_err(|e| e.to_string())?;
    window.popup_menu(&menu).map_err(|e| e.to_string())
}
#[tauri::command]
pub fn set_mouse_passthrough(app: AppHandle, enabled: bool) -> Result<(), String> {
    set(&app, enabled)
}
#[tauri::command]
pub fn get_mouse_passthrough(app: AppHandle) -> bool {
    app.state::<PetInteractionState>().enabled()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taskbar_uses_monitor_work_area_and_dpi() {
        let rules = taskbar_rules();
        assert!(rules.above_px > 0.0 && rules.overlap_px >= 0.0);
        let range = (rules.above_px * 1.5).floor() as i32;
        assert_eq!(taskbar_offset(1040 - range, 1080, 1040, 1.5), Some(range));
        assert_eq!(taskbar_offset(1039 - range, 1080, 1040, 1.5), None);
        assert_eq!(taskbar_offset(1040, 1080, 1040, 1.0), Some(0));
        assert_eq!(taskbar_offset(-38, 0, -48, 1.0), Some(-10));
        assert_eq!(taskbar_offset(-8, 0, 0, 2.0), None);
        assert_eq!(taskbar_offset(1070, 1080, 1080, 1.0), None);
        assert_eq!(taskbar_offset(1100, 1080, 1040, 1.0), None);
    }

    #[test]
    fn drag_requires_an_actual_change_of_the_bottom_center() {
        let start = PetPlacement {
            center: -40,
            bottom: 710,
            snap: None,
        };
        assert!(!start.moved(-40, 710));
        assert!(!start.moved(-38, 709));
        assert!(start.moved(120, 710));
        assert!(start.moved(-40, 1040));
    }

    #[test]
    fn a_second_press_cannot_lose_the_drag_end_or_snap_the_old_position() {
        let mut drag = DragState::default();
        let start = PetPlacement {
            center: 400,
            bottom: 600,
            snap: None,
        };
        let first = drag.begin(start);
        assert!(!drag.moved(401, 600));
        assert!(drag.moved(408, 600));
        assert!(!drag.moved(410, 600));
        let next = drag.begin(start);
        assert_eq!(drag.finish(first.serial), None);
        assert_eq!(drag.finish(next.serial), Some(true));
        assert_eq!(drag.finish(next.serial), None);
        let click = drag.begin(start);
        assert_eq!(drag.finish(click.serial), Some(false));
    }

    #[test]
    fn stacked_screens_do_not_share_a_bottom_edge() {
        assert!(can_dock(0, -48, 24, 1.5));
        assert!(!can_dock(0, -12, 16, 1.0));
        assert!(!can_dock(1080, 1080, 16, 1.0));
        assert!(can_dock(2160, 2112, 32, 2.0));
        // 上屏从 -1440 到 0，底部任务栏 72 个物理像素；下屏从 0 到 1080。
        assert!(supports_peek(-72, 0, -72, 1.5));
        assert!(!supports_peek(-72, 1080, 1040, 1.0));
        assert!(!supports_peek(-2, 0, 0, 1.5));
        assert!(!supports_peek(-2, 0, -2, 1.5));
        assert!(!supports_peek(-88, 0, -72, 1.5));
        assert!(supports_peek(1041, 1080, 1040, 1.0));
        assert!(!supports_peek(1040, 1040, 1040, 1.0));
        assert!(!supports_peek(1070, 1080, 1070, 2.0));
        assert!(supports_peek(2112, 2160, 2112, 2.0));
    }

    #[test]
    fn glide_is_horizontal_bounded_and_never_teleports_an_offscreen_pet() {
        let lane = GlideLane {
            left: -1920,
            right: -480,
        };
        assert_eq!(lane.step(-670, -1), Some(-671));
        assert_eq!(lane.step(-1919, -3), Some(-1920));
        assert_eq!(lane.step(-1920, -1), None);
        assert_eq!(lane.step(-482, 3), Some(-480));
        assert_eq!(lane.step(-480, 1), None);
        assert_eq!(lane.step(-360, 1), None);
        assert_eq!(lane.step(-360, -1), Some(-361));
        assert_eq!(lane.step(-700, i32::MIN), None);
        assert_eq!(lane.step(-700, 4), None);
        assert_eq!(lane.step(-700, 0), None);
        assert_eq!(
            GlideLane {
                left: 100,
                right: 80
            }
            .step(100, 1),
            None
        );
    }
}
