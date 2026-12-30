//! 角色旁的头饰和动作按钮。独立透明窗只负责展示和选择，动作仍在桌宠窗口播放。
use crate::{native_hit_test, pet_interaction, settings::PetHead};
use serde::{Deserialize, Serialize};
use std::{sync::Mutex, time::Duration};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewWindow};

pub(super) const PANEL: &str = "pet-controls";
const PET: &str = "pet";
const CHANGED: &str = "pet-controls-changed";
const HOVER: &str = "pet-controls-hover";

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Pose {
    Standing,
    Reading,
    Seated,
    Dozing,
    Stretching,
    Peeking,
    Gliding,
}

impl Pose {
    fn taskbar(self) -> bool {
        matches!(self, Self::Peeking | Self::Gliding)
    }

    fn seated(self) -> bool {
        matches!(self, Self::Seated | Self::Dozing | Self::Stretching)
    }

    fn menu_height(self) -> f64 {
        // 每行 36 个逻辑像素，顶部和底部各留 5 个像素。
        let rows = if self.taskbar() {
            3
        } else if self.seated() {
            6
        } else {
            4
        };
        (10 + rows * 36) as f64
    }

    fn offers(self, target: Self, can_peek: bool) -> bool {
        if self.taskbar() {
            target.taskbar() || target == Self::Standing
        } else if matches!(target, Self::Dozing | Self::Stretching) {
            self.seated()
        } else {
            target != Self::Gliding && (target != Self::Peeking || can_peek)
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Request {
    pose: Pose,
    head: PetHead,
    scale: f64,
    book_right: Option<f64>,
}

#[derive(Clone, Copy, Debug, Serialize)]
struct BoxArea {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl BoxArea {
    fn contains(self, x: f64, y: f64, radius: f64) -> bool {
        let dx = x - x.clamp(self.x + radius, self.x + self.width - radius);
        let dy = y - y.clamp(self.y + radius, self.y + self.height - radius);
        dx * dx + dy * dy <= radius * radius
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct View {
    pose: Pose,
    head: PetHead,
    left: bool,
    can_peek: bool,
    rail: BoxArea,
    menu: BoxArea,
}

#[derive(Clone, Copy)]
struct Placement {
    origin: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
    dpi: f64,
    covers_book: bool,
    view: View,
}

// 位置相对人物的脚底中心。画幅两侧留白、历史气泡撑出的窗口宽高不参与按钮间距。
fn place(
    request: Request,
    center: i32,
    feet: i32,
    work: &tauri::PhysicalRect<i32, u32>,
    dpi: f64,
    can_peek: bool,
) -> Placement {
    let px = |n: f64| (n * dpi).round() as i32;
    let scale = request.scale.clamp(0.6, 1.5);
    let (radius, lift) = match request.pose {
        Pose::Standing | Pose::Reading => (70., 70. * scale),
        Pose::Seated | Pose::Dozing | Pose::Stretching => (72., 64. * scale),
        Pose::Peeking => (64., 44.),
        Pose::Gliding => (73., 55. * scale),
    };
    let gap = (radius * scale).round() + 4.;
    let elevation = lift.round().clamp(40., 77.);
    let x0 = work.position.x;
    let y0 = work.position.y;
    let x1 = x0 + work.size.width as i32;
    let y1 = y0 + work.size.height as i32;
    let book = request.book_right.unwrap_or(0.);
    // 优先在人物右边。贴右边缘时先收窄菜单，连一列图标也放不下才翻到另一侧。
    let room = ((x1 - center) as f64 / dpi).floor() - gap + 8.;
    let left = room < 100. && center - x0 > x1 - center;
    let menu_start = if left {
        10.
    } else {
        // 给书的外沿再留 4 像素。小号探头和放大后的阅读画布里，书与人物的距离不同。
        (book - gap + 12.).clamp(52., (room - 142.).max(52.))
    };
    let menu_width = if left {
        132.
    } else {
        (room - menu_start - 10.).clamp(38., 132.)
    };
    let width = if left {
        194.
    } else {
        menu_start + menu_width + 10.
    };
    let menu_height = request.pose.menu_height();
    let height = (menu_height + 16.).max(192.);
    let x = if left {
        center - px(gap + width - 8.)
    } else {
        center + px(gap - 8.)
    };
    let y = feet - px(elevation + height / 2.);
    let origin = PhysicalPosition::new(
        x.clamp(x0, (x1 - px(width)).max(x0)),
        y.clamp(y0, (y1 - px(height)).max(y0)),
    );
    let rail = BoxArea {
        x: if left { width - 44. } else { 8. },
        y: ((feet - origin.y) as f64 / dpi - elevation - 39.)
            .round()
            .clamp(8., height - 86.),
        width: 36.,
        height: 78.,
    };
    // 只扩展独立按钮窗。角色窗、脚底和透明区域的穿透规则不变。
    let menu = BoxArea {
        x: menu_start,
        y: (rail.y - 17.).clamp(8., height - menu_height - 8.),
        width: menu_width,
        height: menu_height,
    };
    Placement {
        origin,
        size: PhysicalSize::new(px(width) as u32, px(height) as u32),
        dpi,
        covers_book: !left && book > gap + menu_start - 8.,
        view: View {
            pose: request.pose,
            head: request.head,
            left,
            can_peek,
            rail,
            menu,
        },
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
enum Target {
    Head,
    Motion,
    Menu,
}

impl Placement {
    // 保持展开与实际可点击是两件事。穿过辫子旁的空隙、两枚按钮之间、飞出菜单前都不拦截桌面。
    fn pointer(&self, screen_x: i32, screen_y: i32, expanded: bool) -> (Option<Target>, bool) {
        let x = (screen_x - self.origin.x) as f64 / self.dpi;
        let y = (screen_y - self.origin.y) as f64 / self.dpi;
        let View {
            rail, menu, left, ..
        } = self.view;
        // 圆形按钮和角上的小标都能点，四角的空白可穿透。
        let button = |top: f64| {
            let circle = BoxArea {
                y: top,
                height: rail.width,
                ..rail
            };
            let badge = BoxArea {
                x: if left {
                    rail.x - 2.
                } else {
                    rail.x + rail.width - 13.
                },
                y: top + rail.width - 14.,
                width: 15.,
                height: 15.,
            };
            circle.contains(x, y, rail.width / 2.) || badge.contains(x, y, 7.5)
        };
        let hit = if button(rail.y) {
            Some(Target::Head)
        } else if button(rail.y + rail.height - rail.width) {
            Some(Target::Motion)
        } else if expanded && menu.contains(x, y, 14.) {
            Some(Target::Menu)
        } else {
            None
        };
        let toward = if left {
            rail.x + rail.width - x
        } else {
            x - rail.x
        };
        let bridge = (-64.0..=40.).contains(&toward)
            && (rail.y - 10. ..=rail.y + rail.height + 10.).contains(&y);
        let between = expanded
            && x >= rail.x.min(menu.x)
            && x <= (rail.x + rail.width).max(menu.x + menu.width)
            && y >= menu.y.min(rail.y)
            && y <= (menu.y + menu.height).max(rail.y + rail.height);
        (hit, hit.is_some() || bridge || between)
    }
}

#[derive(Default)]
struct State {
    panel: Option<Placement>,
    expanded: bool,
    held: bool,
    hit: Option<Target>,
    revision: u64,
}

#[derive(Default)]
pub(super) struct PetControls(Mutex<State>);

impl PetControls {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

pub(super) fn is_open(app: &AppHandle) -> bool {
    app.state::<PetControls>().lock().panel.is_some()
}

fn require(window: &WebviewWindow, label: &str) -> Result<(), String> {
    if window.label() != label {
        return Err("当前窗口无权操作桌宠按钮".into());
    }
    Ok(())
}

// 共用现有鼠标钩子。移动时只比较矩形，命中状态改变才切换穿透或发送事件。
pub(super) fn pointer(app: &AppHandle, x: i32, y: i32) -> bool {
    let controls = app.state::<PetControls>();
    let mut state = controls.lock();
    let Some(panel) = state.panel else {
        return false;
    };
    let (hit, held) = panel.pointer(x, y, state.expanded);
    let old = std::mem::replace(&mut state.hit, hit);
    let change_hold = std::mem::replace(&mut state.held, held) != held;
    drop(state);
    if old.is_some() != hit.is_some() {
        if let Some(window) = app.get_webview_window(PANEL) {
            let _ = window.set_ignore_cursor_events(hit.is_none());
        }
    }
    // 快速移到按钮后停住，Windows 刚关闭穿透时 WebView2 可能还没收到 pointerenter。
    if hit != old {
        let _ = app.emit_to(PANEL, "pet-control-pointed", hit);
    }
    if change_hold {
        let _ = app.emit_to(PET, HOVER, held);
    }
    hit.is_some()
}

fn close(app: &AppHandle, immediate: bool) {
    let controls = app.state::<PetControls>();
    let mut state = controls.lock();
    if state.panel.take().is_none() && !immediate {
        return;
    }
    state.revision = state.revision.wrapping_add(1);
    let revision = state.revision;
    state.expanded = false;
    state.hit = None;
    state.held = false;
    drop(state);
    let Some(window) = app.get_webview_window(PANEL) else {
        return;
    };
    let _ = window.set_ignore_cursor_events(true);
    let _ = window.emit_to(PANEL, CHANGED, Option::<View>::None);
    if immediate {
        let _ = window.hide();
        return;
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(150)).await;
        let panel = window.clone();
        let _ = window.run_on_main_thread(move || {
            if panel.state::<PetControls>().lock().revision == revision {
                let _ = panel.hide();
            }
        });
    });
}

pub(super) fn dismiss(app: &AppHandle) {
    if app.state::<PetControls>().lock().panel.is_none() {
        return;
    }
    close(app, true);
    let _ = app.emit_to(PET, "pet-controls-dismissed", ());
}

#[tauri::command]
pub(super) fn set_pet_controls(
    window: WebviewWindow,
    request: Option<Request>,
) -> Result<(), String> {
    require(&window, PET)?;
    let app = window.app_handle();
    let Some(request) = request else {
        close(app, false);
        return Ok(());
    };
    if app
        .state::<pet_interaction::PetInteractionState>()
        .enabled()
    {
        return Ok(());
    }
    let Some(anchor) = native_hit_test::pet_feet(app, false) else {
        return Ok(());
    };
    let pos = window.outer_position().map_err(|e| e.to_string())?;
    let size = window.outer_size().map_err(|e| e.to_string())?;
    let center = pos.x + size.width as i32 / 2;
    let feet = pos.y + anchor.round() as i32;
    let monitor = window
        .monitor_from_point(center as f64, (feet - 1) as f64)
        .map_err(|e| e.to_string())?
        .ok_or("找不到桌宠所在显示器")?;
    let work = monitor.work_area();
    let can_peek = pet_interaction::can_dock(
        monitor.position().y + monitor.size().height as i32,
        work.position.y + work.size.height as i32,
        size.height as i32 - anchor.round() as i32,
        monitor.scale_factor(),
    );
    let placement = place(
        request,
        center,
        feet,
        work,
        monitor.scale_factor(),
        can_peek,
    );
    let panel = app.get_webview_window(PANEL).ok_or("找不到桌宠按钮窗口")?;
    let controls = app.state::<PetControls>();
    let old = controls.lock().panel;
    if old.is_none() {
        panel
            .set_ignore_cursor_events(true)
            .map_err(|e| e.to_string())?;
    }
    if !old.is_some_and(|p| p.origin == placement.origin && p.size == placement.size) {
        panel
            .set_position(placement.origin)
            .and_then(|_| panel.set_size(placement.size))
            .map_err(|e| e.to_string())?;
    }
    {
        let mut state = controls.lock();
        state.revision = state.revision.wrapping_add(1);
        state.panel = Some(placement);
    }
    // 隐藏验收窗口也走相同的布局和 IPC，但绝不在用户桌面展示。
    if old.is_none() && window.is_visible().unwrap_or(false) {
        panel.show().map_err(|e| e.to_string())?;
    }
    panel
        .emit_to(PANEL, CHANGED, placement.view)
        .map_err(|e| e.to_string())?;
    native_hit_test::refresh_pointer(app);
    Ok(())
}

#[tauri::command]
pub(super) fn get_pet_controls(window: WebviewWindow) -> Result<Option<View>, String> {
    require(&window, PANEL)?;
    let current = window.state::<PetControls>().lock().panel;
    Ok(current.map(|panel| panel.view))
}

#[tauri::command]
pub(super) fn set_pose_menu(window: WebviewWindow, open: bool) -> Result<(), String> {
    require(&window, PANEL)?;
    let covers_book = {
        let controls = window.state::<PetControls>();
        let mut state = controls.lock();
        state.expanded = open && state.panel.is_some();
        state.expanded && state.panel.is_some_and(|p| p.covers_book)
    };
    let _ = window.emit_to(PET, "pet-controls-cover-book", covers_book);
    native_hit_test::refresh_pointer(window.app_handle());
    Ok(())
}

#[tauri::command]
pub(super) fn choose_pet_pose(window: WebviewWindow, pose: Pose) -> Result<(), String> {
    require(&window, PANEL)?;
    let controls = window.state::<PetControls>();
    let state = controls.lock();
    let Some(panel) = state.panel.filter(|_| state.expanded) else {
        return Err("请先展开动作菜单".into());
    };
    if !panel.view.pose.offers(pose, panel.view.can_peek) {
        return Err("当前姿势无法切换到这个动作".into());
    }
    drop(state);
    window
        .emit_to(PET, "pet-pose-requested", pose)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(pose: Pose, scale: f64, dpi: f64, room: i32, book_right: Option<f64>) -> Placement {
        let work = tauri::PhysicalRect {
            position: PhysicalPosition::new(-1920, -1080),
            size: PhysicalSize::new(1920, 1032),
        };
        place(
            Request {
                pose,
                head: PetHead::Hat,
                scale,
                book_right,
            },
            -room,
            -48,
            &work,
            dpi,
            true,
        )
    }

    #[test]
    fn follows_the_character_at_all_scales_on_the_upper_display() {
        for pose in [
            Pose::Standing,
            Pose::Reading,
            Pose::Seated,
            Pose::Dozing,
            Pose::Stretching,
            Pose::Peeking,
            Pose::Gliding,
        ] {
            for scale in [0.6, 1., 1.5] {
                for dpi in [1., 1.25, 1.5, 2.] {
                    let p = layout(pose, scale, dpi, 920, Some(158.));
                    let View { rail, menu, .. } = p.view;
                    assert!(!p.view.left);
                    let x = (p.origin.x + 920) as f64 / dpi + rail.x;
                    assert!((63. * scale..=73. * scale + 5.).contains(&x));
                    assert!(rail.x + rail.width < menu.x);
                    assert!(menu.x + menu.width <= p.size.width as f64 / dpi);
                    assert!(p.origin.y + p.size.height as i32 <= -48);
                    assert!(p.origin.y >= -1080);
                    assert_eq!(rail.width, 36.);
                    assert_eq!(menu.width, 132.);
                    assert_eq!(menu.height, pose.menu_height());
                    assert!(menu.y + menu.height + 8. <= p.size.height as f64 / dpi + 0.5);
                }
            }
        }
    }

    #[test]
    fn only_seated_pets_offer_the_two_extra_rows() {
        for pose in [Pose::Standing, Pose::Reading, Pose::Peeking, Pose::Gliding] {
            assert!(!pose.offers(Pose::Dozing, true));
            assert!(!pose.offers(Pose::Stretching, false));
        }
        for pose in [Pose::Seated, Pose::Dozing, Pose::Stretching] {
            assert!(pose.offers(Pose::Dozing, false));
            assert!(pose.offers(Pose::Stretching, false));
            let placement = layout(pose, 1., 1.25, 700, None);
            let menu = placement.view.menu;
            assert_eq!(menu.height, 226.);
            let x = placement.origin.x + ((menu.x + 18.) * placement.dpi).round() as i32;
            let y = placement.origin.y + ((menu.y + 203.) * placement.dpi).round() as i32;
            assert_eq!(placement.pointer(x, y, true).0, Some(Target::Menu));
            assert_eq!(placement.pointer(x, y, false).0, None);
        }
    }

    #[test]
    fn taskbar_choices_require_a_docked_pet_and_keep_an_exit() {
        for pose in [Pose::Standing, Pose::Reading, Pose::Seated] {
            assert!(!pose.offers(Pose::Gliding, true));
            assert!(!pose.offers(Pose::Peeking, false));
            assert!(pose.offers(Pose::Peeking, true));
        }
        for pose in [Pose::Gliding, Pose::Peeking] {
            assert!(pose.offers(Pose::Gliding, true));
            assert!(pose.offers(Pose::Peeking, true));
            assert!(pose.offers(Pose::Standing, false));
            assert!(!pose.offers(Pose::Reading, true));
            assert!(!pose.offers(Pose::Seated, true));
        }
    }

    #[test]
    fn menu_clears_the_book_whenever_the_monitor_has_room() {
        for (pose, scale, book) in [
            (Pose::Peeking, 0.6, 139.),
            (Pose::Standing, 1., 158.),
            (Pose::Reading, 1.5, 207.),
            (Pose::Peeking, 1.5, 207.),
        ] {
            let p = layout(pose, scale, 1.25, 920, Some(book));
            let start = (p.origin.x + 920) as f64 / p.dpi + p.view.menu.x;
            assert!(!p.covers_book);
            assert!(start - book >= 3.5);
            assert_eq!(p.view.menu.width, 132.);
        }
        let compact = layout(Pose::Standing, 1., 1., 184, Some(158.));
        assert!(compact.covers_book && compact.view.menu.width < 132.);
    }

    #[test]
    fn opening_the_menu_does_not_move_buttons_or_capture_the_gaps() {
        for room in [700, 184, 170, 90] {
            let p = layout(Pose::Standing, 1., 1., room, Some(158.));
            let View {
                rail, menu, left, ..
            } = p.view;
            assert_eq!(left, room == 90);
            assert!(p.origin.x + p.size.width as i32 <= 0);
            let at = |x: f64, y: f64, expanded: bool| {
                p.pointer(p.origin.x + x as i32, p.origin.y + y as i32, expanded)
            };
            let x = rail.x + 18.;
            assert_eq!(at(rail.x + 1., rail.y + 1., false), (None, true));
            assert_eq!(at(x, rail.y + 18., false), (Some(Target::Head), true));
            assert_eq!(at(x, rail.y + 39., false), (None, true));
            assert_eq!(at(x, rail.y + 60., true), (Some(Target::Motion), true));
            let item = menu.x + menu.width / 2.;
            assert_eq!(at(item, menu.y + 28., false), (None, false));
            assert_eq!(at(item, menu.y + 28., true), (Some(Target::Menu), true));
            let bridge = if left {
                menu.x + menu.width + 3.
            } else {
                menu.x - 3.
            };
            assert_eq!(at(bridge, rail.y + 60., true), (None, true));
            assert_eq!(at(0., 0., true), (None, false));
        }
    }
}
