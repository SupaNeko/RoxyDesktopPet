//! 魔法书的独立透明窗口。默认跟随桌宠的可见内容，只有从标题栏拖动才记录绝对位置。
//! 窗口状态不携带动作配置，翻书、定位、拖动都不会创建子进程。
use crate::{
    local_action_commands::check, local_actions::LocalActions, pet_interaction::PetInteractionState,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU32, Ordering},
        Mutex, MutexGuard,
    },
    time::Duration,
};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};

pub(super) const PANEL: &str = "action-book";
const PET: &str = "pet";
const CHANGED: &str = "action-book-changed";
// 退出过渡 180 毫秒，留一帧给 WebView2 提交最后一次绘制。
const HIDE_DELAY: Duration = Duration::from_millis(220);

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
struct Point {
    x: i32,
    y: i32,
}
impl From<PhysicalPosition<i32>> for Point {
    fn from(p: PhysicalPosition<i32>) -> Self {
        Self { x: p.x, y: p.y }
    }
}

#[derive(Clone, Copy, Debug)]
struct Area {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

impl Area {
    fn clamp(self, p: Point, width: i32, height: i32) -> Point {
        Point {
            x: p.x.clamp(self.x, self.x + (self.width - width).max(0)),
            y: p.y.clamp(self.y, self.y + (self.height - height).max(0)),
        }
    }

    /// 按工作区计算，给任务栏留出位置。上方不够时用较宽的一侧，其次才是下方。
    fn above(self, pet: Area, width: i32, height: i32, gap: i32) -> Point {
        let center = pet.x + (pet.width - width) / 2;
        let above = pet.y - height - gap;
        let left = pet.x - self.x;
        let right = self.x + self.width - pet.x - pet.width;
        let below = pet.y + pet.height + gap;
        let point = if above >= self.y {
            Point {
                x: center,
                y: above,
            }
        } else if left.max(right) >= width + gap {
            Point {
                x: if left > right {
                    pet.x - gap - width
                } else {
                    pet.x + pet.width + gap
                },
                y: pet.y + (pet.height - height) / 2,
            }
        } else if below + height <= self.y + self.height {
            Point {
                x: center,
                y: below,
            }
        } else {
            // 极小工作区优先保留可拖动的标题栏，并尽量避开桌宠。
            Point {
                x: if left > right {
                    self.x
                } else {
                    self.x + self.width - width
                },
                y: if pet.y - self.y >= self.y + self.height - below {
                    self.y
                } else {
                    self.y + self.height - height
                },
            }
        };
        self.clamp(point, width, height)
    }
}

#[derive(Default)]
struct Placement {
    open: bool,
    generation: u64,
    saved: Option<Point>,
    drag_origin: Option<Point>,
    dirty: bool,
}
impl Placement {
    fn set_open(&mut self, open: bool) -> u64 {
        self.open = open;
        self.generation += 1;
        self.drag_origin = None;
        self.generation
    }

    fn should_hide(&self, generation: u64) -> bool {
        !self.open && self.generation == generation
    }

    fn moved(&mut self, point: Point) -> bool {
        if !self.open
            || self.drag_origin.is_none()
            || self.drag_origin == Some(point)
            || self.saved == Some(point)
        {
            return false;
        }
        self.drag_origin = Some(point);
        self.saved = Some(point);
        let schedule = !self.dirty;
        self.dirty = true;
        schedule
    }
}

pub(super) struct ActionBook {
    path: PathBuf,
    state: Mutex<Placement>,
    visible_height: AtomicU32,
    // 初次启用时才准备魔法书面板的 WebView，未使用插件的用户没有这部分常驻开销。
    creating: tokio::sync::Mutex<()>,
}

impl ActionBook {
    pub fn new(dir: &Path) -> Self {
        let path = dir.join("action-book-position.json");
        let saved = fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok());
        Self {
            path,
            state: Mutex::new(Placement {
                saved,
                ..Placement::default()
            }),
            visible_height: AtomicU32::new(0),
            creating: tokio::sync::Mutex::new(()),
        }
    }

    /// 只有面板标题栏的拖动手势会开启位置记忆，自动跟随产生的 Moved 消息不落盘。
    pub fn start_move(&self, window: &WebviewWindow) -> Result<(), String> {
        let origin = window.outer_position().map_err(|e| e.to_string())?;
        let mut state = self.lock();
        if !state.open {
            return Err("快捷面板尚未打开".into());
        }
        state.drag_origin = Some(origin.into());
        Ok(())
    }

    pub fn is_open(&self) -> bool {
        self.lock().open
    }

    fn lock(&self) -> MutexGuard<'_, Placement> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    // 移动中合并写入。关闭和正常退出时也会提交最后一次拖动。
    fn flush(&self) -> Result<(), String> {
        let mut state = self.lock();
        if !state.dirty {
            return Ok(());
        }
        let saved = state.saved;
        let write = || -> std::io::Result<()> {
            let parent = self.path.parent().expect("面板位置的父目录");
            fs::create_dir_all(parent)?;
            let mut file = tempfile::NamedTempFile::new_in(parent)?;
            file.write_all(&serde_json::to_vec(&saved)?)?;
            file.persist(&self.path)?;
            Ok(())
        };
        state.dirty = false;
        write().map_err(|_| "无法保存快捷面板的位置，请检查数据目录权限".into())
    }

    pub fn save(&self) {
        if let Err(message) = self.flush() {
            log_warn!("{message}");
        }
    }
}

#[derive(Serialize)]
pub(super) struct BookStatus {
    available: bool,
    open: bool,
}

fn count(app: &AppHandle) -> usize {
    app.state::<LocalActions>().quick_count()
}

fn attach(panel: &WebviewWindow) {
    let app = panel.app_handle().clone();
    panel.on_window_event(move |event| match event {
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            close(&app);
        }
        WindowEvent::Moved(point) => {
            let book = app.state::<ActionBook>();
            if book.lock().moved((*point).into()) {
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(220)).await;
                    handle.state::<ActionBook>().save();
                });
            }
        }
        _ => {}
    });
}

async fn prepare(app: &AppHandle) -> Result<WebviewWindow, String> {
    let book = app.state::<ActionBook>();
    let _guard = book.creating.lock().await;
    if let Some(panel) = app.get_webview_window(PANEL) {
        return Ok(panel);
    }
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|entry| entry.label == PANEL)
        .ok_or("缺少快捷面板窗口配置")?;
    let panel = WebviewWindowBuilder::from_config(app, config)
        .and_then(|builder| builder.build())
        .map_err(|_| "创建快捷面板失败，可从右键菜单启动动作")?;
    attach(&panel);
    Ok(panel)
}

fn place(app: &AppHandle, panel: &WebviewWindow) -> Result<(), String> {
    let pet = app.get_webview_window(PET).ok_or("桌宠窗口不存在")?;
    let book = app.state::<ActionBook>();
    let pos = pet.outer_position().map_err(|e| e.to_string())?;
    let size = pet.outer_size().map_err(|e| e.to_string())?;
    let height = book.visible_height.load(Ordering::Relaxed);
    let height = if height == 0 { size.height } else { height };
    let visible = Area {
        x: pos.x,
        y: pos.y + size.height as i32 - height as i32,
        width: size.width as i32,
        height: height as i32,
    };
    let saved = {
        let mut state = book.lock();
        state.drag_origin = None;
        state.saved
    };
    // 上次拖去的显示器已断开时回到桌宠附近，不覆盖原来的记录。
    let manual = saved.and_then(|p| {
        pet.monitor_from_point(p.x as f64, p.y as f64)
            .ok()
            .flatten()
            .map(|monitor| (p, monitor))
    });
    let monitor = match &manual {
        Some((_, monitor)) => monitor.clone(),
        None => pet
            .monitor_from_point(
                (visible.x + visible.width / 2) as f64,
                (visible.y + visible.height - 1) as f64,
            )
            .ok()
            .flatten()
            .or_else(|| pet.current_monitor().ok().flatten())
            .ok_or("找不到桌宠所在显示器")?,
    };
    let work = monitor.work_area();
    let bounds = Area {
        x: work.position.x,
        y: work.position.y,
        width: work.size.width as i32,
        height: work.size.height as i32,
    };
    let pixels = |value: i32| (f64::from(value) * monitor.scale_factor()).round() as i32;
    // 三列，最多显示三行，更多动作在面板内滚动。
    let rows = count(app).div_ceil(3).clamp(1, 3) as i32;
    let width = pixels(292).min(bounds.width);
    let height = pixels(64 + rows * 82).min(bounds.height);
    let target = if let Some((point, _)) = manual {
        bounds.clamp(point, width, height)
    } else {
        bounds.above(visible, width, height, pixels(2))
    };
    let position = PhysicalPosition::new(target.x, target.y);
    if panel.outer_position().ok() != Some(position) {
        panel.set_position(position).map_err(|e| e.to_string())?;
    }
    let size = PhysicalSize::new(width as u32, height as u32);
    if panel.outer_size().ok() != Some(size) {
        panel.set_size(size).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// 真实内容高度可能小于历史最大窗口高度，气泡消失后不能在中间留下大片空白。
pub(super) fn update_height(app: &AppHandle, height: u32) {
    let book = app.state::<ActionBook>();
    if book.visible_height.swap(height, Ordering::Relaxed) != height {
        follow_pet(app);
    }
}

pub(super) fn follow_pet(app: &AppHandle) {
    let book = app.state::<ActionBook>();
    {
        let state = book.lock();
        if !state.open || state.saved.is_some() {
            return;
        }
    }
    if let Some(panel) = app.get_webview_window(PANEL) {
        let _ = place(app, &panel);
    }
}

pub(super) fn registry_changed(app: &AppHandle) {
    if count(app) == 0 {
        close(app);
    } else if app.state::<ActionBook>().is_open() {
        if let Some(panel) = app.get_webview_window(PANEL) {
            let _ = place(app, &panel);
        }
    }
    let _ = app.emit(CHANGED, ());
}

pub(super) fn close(app: &AppHandle) {
    let book = app.state::<ActionBook>();
    let generation = {
        let mut state = book.lock();
        if !state.open {
            return;
        }
        state.set_open(false)
    };
    let _ = app.emit(CHANGED, ());
    book.save();
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(HIDE_DELAY).await;
        // 同一窗口反复开合时，旧的退出动画不能隐藏后来重新打开的面板。
        let app = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            if app.state::<ActionBook>().lock().should_hide(generation) {
                if let Some(panel) = app.get_webview_window(PANEL) {
                    let _ = panel.hide();
                }
            }
        });
    });
}

#[tauri::command]
pub(super) async fn get_action_book(
    app: AppHandle,
    window: WebviewWindow,
) -> Result<BookStatus, String> {
    check(&window, &[PET, PANEL])?;
    let available = count(&app) > 0;
    if available && window.label() == PET {
        prepare(&app).await?;
    }
    let open = app.state::<ActionBook>().is_open();
    Ok(BookStatus { available, open })
}

#[tauri::command]
pub(super) async fn set_action_book_open(
    app: AppHandle,
    window: WebviewWindow,
    open: bool,
) -> Result<(), String> {
    check(&window, &[PET, PANEL])?;
    if !open {
        close(&app);
        return Ok(());
    }
    if window.label() != PET || app.state::<PetInteractionState>().enabled() || count(&app) == 0 {
        return Err("请从桌宠旁的魔法书打开已启用的动作".into());
    }
    let panel = prepare(&app).await?;
    place(&app, &panel)?;
    let book = app.state::<ActionBook>();
    book.lock().set_open(true);
    if count(&app) == 0 || app.state::<PetInteractionState>().enabled() {
        close(&app);
        return Ok(());
    }
    // 隐藏中的桌宠不能在其他全屏应用上意外弹窗。
    if window.is_visible().unwrap_or(false) {
        if let Err(e) = panel.show().and_then(|_| panel.set_focus()) {
            close(&app);
            return Err(format!("打开快捷面板失败：{e}"));
        }
    }
    let _ = app.emit(CHANGED, ());
    Ok(())
}

#[tauri::command]
pub(super) async fn drag_action_book(app: AppHandle, window: WebviewWindow) -> Result<(), String> {
    check(&window, &[PANEL])?;
    let book = app.state::<ActionBook>();
    book.start_move(&window)?;
    window.start_dragging().map_err(|_| {
        book.lock().drag_origin = None;
        "无法拖动快捷面板".to_owned()
    })
}

#[tauri::command]
pub(super) async fn reset_action_book(app: AppHandle, window: WebviewWindow) -> Result<(), String> {
    check(&window, &[PANEL])?;
    let book = app.state::<ActionBook>();
    {
        let mut state = book.lock();
        state.saved = None;
        state.drag_origin = None;
        state.dirty = true;
    }
    place(&app, &window)?;
    book.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    const WORK: Area = Area {
        x: -1920,
        y: 20,
        width: 1920,
        height: 1040,
    };
    const PET_AREA: Area = Area {
        x: -600,
        y: 790,
        width: 320,
        height: 230,
    };

    #[test]
    fn defaults_to_centered_above_and_moves_aside_when_needed() {
        let above = WORK.above(PET_AREA, 292, 228, 2);
        assert_eq!(above, Point { x: -586, y: 560 });
        let top = Area { y: 20, ..PET_AREA };
        let left = WORK.above(top, 292, 310, 2);
        assert!(left.x + 292 < top.x);
        assert_eq!(left.y, 20);
        let right = WORK.above(Area { x: -1910, ..top }, 292, 146, 2);
        assert!(right.x > -1910 + 320);
        let narrow = Area {
            x: -610,
            width: 340,
            ..WORK
        };
        let below = narrow.above(top, 292, 310, 2);
        assert!(below.y > top.y + top.height);
        assert_eq!(
            WORK.clamp(Point { x: -1, y: 1050 }, 292, 228),
            Point { x: -292, y: 832 }
        );
    }

    #[test]
    fn only_manual_moves_persist_and_reset_survives_restart() {
        let dir = tempfile::tempdir().unwrap();
        let book = ActionBook::new(dir.path());
        let origin = Point { x: 3, y: 1 };
        let destination = Point { x: -511, y: 213 };
        {
            let mut s = book.lock();
            s.set_open(true);
            assert!(!s.moved(origin));
            s.drag_origin = Some(origin);
            assert!(!s.moved(origin));
            assert_eq!(s.saved, None);
            assert!(s.moved(Point { x: 10, y: 1 }));
            assert!(!s.moved(destination));
            s.set_open(false);
            assert!(!s.moved(origin));
        }
        book.flush().unwrap();
        let fresh = ActionBook::new(dir.path());
        assert_eq!(fresh.lock().saved, Some(destination));
        assert!(!fresh.lock().open);
        {
            let mut s = fresh.lock();
            s.saved = None;
            s.dirty = true;
        }
        fresh.flush().unwrap();
        assert!(ActionBook::new(dir.path()).lock().saved.is_none());
        fs::write(&fresh.path, "bad data").unwrap();
        assert!(ActionBook::new(dir.path()).lock().saved.is_none());
    }

    #[test]
    fn late_close_never_hides_a_reopened_book() {
        let mut state = Placement::default();
        state.set_open(true);
        let first = state.set_open(false);
        assert!(state.should_hide(first));
        state.set_open(true);
        assert!(!state.should_hide(first));
        let last = state.set_open(false);
        assert!(!state.should_hide(first));
        assert!(state.should_hide(last));
    }
}
