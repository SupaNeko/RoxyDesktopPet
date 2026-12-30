#[macro_use]
mod logger;
mod llm;

mod action_book;
mod agent;
mod asr;
mod audio;
mod chat_tools;
mod commands;
mod companion;
mod config;
mod conversation;
mod db;
#[cfg(all(test, windows, feature = "desktop-smoke"))]
mod desktop_smoke;
mod fullscreen_watch;
mod global_input;
mod gpt_sovits;
mod hook_server;
mod intent;
mod learning_agent;
mod learning_guide;
mod learning_intent;
mod learning_plan;
mod learning_store;
mod local_action_commands;
mod local_action_process;
mod local_action_protocol;
mod local_action_store;
#[cfg(all(test, windows))]
mod local_action_tests;
mod local_actions;
mod mcp;
mod mcp_commands;
mod mcp_config;
mod media_control;
mod memory;
mod memory_store;
mod mood;
mod native_hit_test;
mod observer;
mod persona;
mod pet_controls;
#[cfg(windows)]
mod pet_controls_frame;
mod pet_interaction;
mod reminder_store;
mod reply;
mod schedule_store;
mod scheduler;
mod schema;
mod search;
mod settings;
mod settings_store;
mod study;
mod study_commands;
mod study_store;
mod system_monitor;
mod tool_hook;
mod tool_hook_config;
mod turns;
mod usage;
mod voice_commands;
mod voice_manager;
mod voice_output;
mod voice_reference;
mod voice_vram;

use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{Mutex as StdMutex, OnceLock},
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Emitter, Manager, WindowEvent,
};
use tokio::sync::Mutex;

pub use turns::ConversationState;

/// 将数据库中的自启配置同步到 Windows 当前用户启动项。
pub(crate) fn sync_autostart_enabled(app: &tauri::AppHandle, enabled: bool) -> Result<(), String> {
    use tauri_plugin_autostart::ManagerExt;

    let autostart = app.autolaunch();
    if enabled {
        // 开启时总是重写启动项，确保应用重装或路径变化后仍指向当前 exe。
        return autostart
            .enable()
            .map_err(|error| format!("更新开机自启设置失败：{error}"));
    }
    // 关闭时先确认启动项存在再删除：auto-launch 的 disable() 在注册表值缺失时
    // 会报「系统找不到指定的文件 (os error 2)」，启动项本就不存在属于正常情况。
    let current = autostart
        .is_enabled()
        .map_err(|error| format!("读取开机自启状态失败：{error}"))?;
    if !current {
        return Ok(());
    }
    autostart
        .disable()
        .map_err(|error| format!("更新开机自启设置失败：{error}"))
}

pub use config::{data_dir, AsrEnvConfig, ModelConfig};

#[derive(serde::Deserialize, serde::Serialize)]
struct PetWindowPosition {
    x: i32,
    y: i32,
    #[serde(default)]
    anchored: bool,
}

impl PetWindowPosition {
    fn origin_at_scale(
        &self,
        size: tauri::PhysicalSize<u32>,
        current: f64,
        target: f64,
    ) -> tauri::PhysicalPosition<i32> {
        // 跨屏时 Windows 会按目标屏幕的 DPI 调整无边框窗口的物理尺寸。
        // 保存的是物理锚点，只缩放尺寸，再从底部中心反推左上角。
        let projected = size.to_logical::<f64>(current).to_physical::<u32>(target);
        tauri::PhysicalPosition::new(
            self.x.saturating_sub((projected.width / 2) as i32),
            self.y.saturating_sub(projected.height as i32),
        )
    }

    fn anchored_origin(
        &self,
        window: &tauri::WebviewWindow,
    ) -> Option<tauri::PhysicalPosition<i32>> {
        let size = window.outer_size().ok()?;
        let current = window.scale_factor().ok()?;
        // 底边刚好贴着两屏分界时，取窗口内侧的像素，不能选到下一个屏幕。
        let target = window
            .monitor_from_point(f64::from(self.x), f64::from(self.y) - 1.0)
            .ok()
            .flatten()
            .map(|monitor| monitor.scale_factor())
            .unwrap_or(current);
        Some(self.origin_at_scale(size, current, target))
    }
}

#[cfg(test)]
#[test]
fn pet_anchor_stays_fixed_across_monitor_scales() {
    let saved = PetWindowPosition {
        x: 960,
        y: -32,
        anchored: true,
    };
    for (size, from, to, expected) in [
        ((400, 313), 1.25, 1.0, (800, -282)),
        ((320, 250), 1.0, 1.25, (760, -345)),
        ((320, 250), 1.0, 1.0, (800, -282)),
        ((480, 375), 1.5, 1.0, (800, -282)),
    ] {
        let origin = saved.origin_at_scale(tauri::PhysicalSize::new(size.0, size.1), from, to);
        assert_eq!((origin.x, origin.y), expected);
    }
}

static PROGRAMMATIC_PET_POSITIONS: OnceLock<StdMutex<VecDeque<tauri::PhysicalPosition<i32>>>> =
    OnceLock::new();

fn programmatic_pet_positions() -> &'static StdMutex<VecDeque<tauri::PhysicalPosition<i32>>> {
    PROGRAMMATIC_PET_POSITIONS.get_or_init(|| StdMutex::new(VecDeque::new()))
}

pub(crate) fn expect_programmatic_pet_move(position: tauri::PhysicalPosition<i32>) {
    let Ok(mut pending) = programmatic_pet_positions().lock() else {
        return;
    };
    if pending.len() >= 8 {
        pending.pop_front();
    }
    pending.push_back(position);
}

fn consume_programmatic_pet_move(position: tauri::PhysicalPosition<i32>) -> bool {
    let Ok(mut pending) = programmatic_pet_positions().lock() else {
        return false;
    };
    let Some(index) = pending.iter().position(|expected| {
        (position.x - expected.x).abs() <= 2 && (position.y - expected.y).abs() <= 2
    }) else {
        // 用户实际拖动后，先前的程序定位请求已失效。
        pending.clear();
        return false;
    };
    pending.remove(index);
    true
}

fn pet_window_position_path() -> PathBuf {
    data_dir().join("pet-window-position.json")
}

fn load_pet_window_position(window: &tauri::WebviewWindow) -> Option<tauri::PhysicalPosition<i32>> {
    let saved = std::fs::read_to_string(pet_window_position_path()).ok()?;
    let position: PetWindowPosition = serde_json::from_str(&saved).ok()?;
    if position.anchored {
        return position.anchored_origin(window);
    }

    // 兼容早期以左上角记录的位置。新版以底部中心为锚点，气泡高度变化时桌宠不会跳动。
    let migrated = tauri::PhysicalPosition::new(position.x, position.y);
    save_pet_window_position(window, migrated);
    Some(migrated)
}

fn save_pet_window_position(window: &tauri::WebviewWindow, position: tauri::PhysicalPosition<i32>) {
    let Ok(size) = window.outer_size() else {
        return;
    };
    let path = pet_window_position_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let saved = PetWindowPosition {
        x: position.x + size.width as i32 / 2,
        y: position.y + size.height as i32,
        anchored: true,
    };
    if let Ok(json) = serde_json::to_string(&saved) {
        let _ = std::fs::write(path, json);
    }
}

/// 将桌宠窗口重置到主显示器工作区右下角并持久化，
/// 用于显示器调整后保存的坐标越界、桌宠被移出屏幕且无法拖回的场景。
fn reset_pet_window_position(app: &tauri::AppHandle) {
    let Some(window) = app.get_webview_window("pet") else {
        return;
    };
    let Ok(size) = window.outer_size() else {
        return;
    };
    let position = match window.primary_monitor().ok().flatten() {
        Some(monitor) => {
            let area = monitor.work_area();
            let margin = 24i32;
            tauri::PhysicalPosition::new(
                area.position.x + area.size.width as i32 - size.width as i32 - margin,
                area.position.y + area.size.height as i32 - size.height as i32 - margin,
            )
        }
        None => tauri::PhysicalPosition::new(100, 100),
    };
    expect_programmatic_pet_move(position);
    if window.set_position(position).is_ok() {
        save_pet_window_position(&window, position);
        let _ = window.emit_to("pet", "pet-position-reset", ());
        let _ = window.show();
    }
}

// 组装会话状态不启动任何后台服务。桌面集成测试复用同一份状态和命令注册。
fn app_builder(
    db: rusqlite::Connection,
    model: ModelConfig,
    asr_env: AsrEnvConfig,
    data_root: &std::path::Path,
) -> tauri::Builder<tauri::Wry> {
    let auto_move = db::get_settings(&db).is_ok_and(|settings| settings.pet_auto_move);
    tauri::Builder::default()
        // 窗口在 setup 完成前就可能调用命令，因此必须提前注册所需状态。
        .manage(db::DbState(Mutex::new(db)))
        .manage(local_actions::LocalActions::new(data_root))
        .manage(action_book::ActionBook::new(data_root))
        .manage(model)
        .manage(asr_env)
        .manage(gpt_sovits::GptSoVitsState::default())
        .manage(audio::VoiceState::default())
        .manage(global_input::GlobalInputState::default())
        .manage(pet_interaction::PetInteractionState::new(auto_move))
        .manage(pet_controls::PetControls::default())
        .manage(native_hit_test::PetHitTestState::default())
        .manage(ConversationState::default())
        .manage(agent::AgentState::default())
        .manage(observer::ObserverState::default())
        .manage(scheduler::StudyState::default())
        .manage(voice_output::VoiceOutputState::default())
        .manage(tool_hook::ToolHookState::default())
        .manage(mcp::McpState::default())
}

fn command_handler() -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        action_book::get_action_book,
        action_book::set_action_book_open,
        action_book::drag_action_book,
        action_book::reset_action_book,
        local_action_commands::get_local_actions,
        local_action_commands::update_local_actions,
        local_action_commands::list_quick_actions,
        local_action_commands::run_local_action,
        local_action_commands::cancel_local_action,
        local_action_commands::take_local_action_notices,
        local_action_commands::choose_local_action_path,
        settings::get_settings,
        mood::get_mood,
        settings::save_settings,
        commands::list_main_session_history,
        voice_commands::get_voice_runtime,
        conversation::send_text_message,
        agent::list_agent_runs,
        agent::cancel_agent_run,
        agent::organize_study,
        voice_commands::start_voice_listening,
        voice_commands::stop_voice_listening,
        voice_commands::set_voice_input_mode,
        voice_commands::begin_shortcut_capture,
        voice_commands::cancel_shortcut_capture,
        voice_commands::list_microphone_devices,
        memory::list_memories,
        memory::update_memory_document,
        commands::list_todos,
        commands::delete_todo,
        commands::open_app_window,
        commands::show_pet_menu,
        settings::toggle_proactive_enabled,
        settings::toggle_study_enabled,
        study_commands::get_learning_home,
        study_commands::dismiss_study_guide,
        study_commands::list_study_changes,
        study_commands::apply_study_change,
        study_commands::undo_study_change,
        settings::set_pet_outfit,
        settings::set_pet_head,
        voice_commands::test_voice_output,
        commands::list_tool_hook_support,
        commands::write_tool_hook_config,
        commands::remove_tool_hook_config,
        commands::test_tool_hook,
        commands::get_taskbar_apps,
        commands::get_hardware_stats,
        commands::get_now_playing,
        mcp_commands::list_mcp_servers,
        mcp_commands::add_mcp_server,
        mcp_commands::update_mcp_server,
        mcp_commands::remove_mcp_server,
        mcp_commands::set_mcp_server_enabled,
        mcp_commands::list_mcp_server_tools,
        commands::get_usage_stats,
        study_commands::practice_now,
        study_commands::list_group_words,
        study_commands::set_study_group,
        study_commands::reimport_word_groups,
        study_commands::answer_quiz,
        study_commands::dismiss_quiz,
        study_commands::list_study_history,
        pet_interaction::set_mouse_passthrough,
        pet_interaction::get_mouse_passthrough,
        pet_interaction::pet_at_taskbar,
        pet_interaction::dock_pet_for_peek,
        pet_interaction::glide_pet,
        pet_controls::set_pet_controls,
        pet_controls::get_pet_controls,
        pet_controls::set_pose_menu,
        pet_controls::choose_pet_pose,
        native_hit_test::update_pet_hit_test_layout
    ]
}

pub fn run() {
    crate::logger::init();
    let db_path = schema::database_path(&data_dir()).expect("定位本地数据库失败");
    let mut db = db::open(&db_path).expect("打开本地数据库失败");
    learning_store::install(&mut db).expect("初始化日语词本失败");
    log_info!("数据库已打开：{}", db_path.display());
    let voice_policy = db::get_settings(&db)
        .map(|settings| voice_manager::Policy::from(&settings))
        .unwrap_or_default();
    let (model, asr_env) = config::load();
    let mcp_servers = db::list_mcp_servers(&db).unwrap_or_default();

    app_builder(db, model, asr_env, &data_dir())
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .app_name("RoxyDesktopPet")
                .build(),
        )
        .setup(move |app| {
            voice_manager::start(app.handle().clone(), voice_policy);
            global_input::start_listener(app.handle().clone());
            // 真实鼠标事件驱动透明像素穿透，避免轮询。
            global_input::ensure_hooks();
            observer::start(app.handle().clone());
            scheduler::start(app.handle().clone());
            fullscreen_watch::start(app.handle().clone());
            usage::init(app.handle());

            let voice_app = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                if let Err(error) = voice_commands::restore(&voice_app).await {
                    log_warn!("恢复语音输入失败：{error}");
                }
            });

            let hook_app = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                tool_hook::reconcile_server(&hook_app).await;
            });

            // 校正开机自启注册表与数据库配置，覆盖手动删项、重装路径变化等漂移。
            let autostart_app = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let enabled = {
                    let db_state = autostart_app.state::<db::DbState>();
                    let conn = db_state.0.lock().await;
                    match db::get_settings(&conn) {
                        Ok(settings) => settings.autostart_enabled,
                        Err(error) => {
                            log_warn!("读取开机自启设置失败：{error}");
                            return;
                        }
                    }
                };
                if let Err(error) = sync_autostart_enabled(&autostart_app, enabled) {
                    log_warn!("{error}");
                }
            });

            // 启动时拉起已启用的 MCP 服务器（stdio 子进程 + 远程连接）。
            mcp::bootstrap(app.handle().clone(), mcp_servers.clone());

            // 这些页面窗口关闭时只隐藏不销毁，保证菜单再次打开可用。
            for label in ["settings", "todos", "history", "usage"] {
                if let Some(window) = app.get_webview_window(label) {
                    let window_to_hide = window.clone();
                    window.on_window_event(move |event| {
                        if let WindowEvent::CloseRequested { api, .. } = event {
                            api.prevent_close();
                            let _ = window_to_hide.hide();
                        }
                    });
                }
            }

            if let Some(menu_window) = app.get_webview_window("pet-menu") {
                let window_to_hide = menu_window.clone();
                menu_window.on_window_event(move |event| {
                    if let WindowEvent::Focused(false) = event {
                        let _ = window_to_hide.hide();
                    }
                });
            }

            if let Some(panel) = app.get_webview_window(pet_controls::PANEL) {
                #[cfg(windows)]
                if let Err(error) = pet_controls_frame::install(&panel) {
                    log_warn!("初始化桌宠悬浮按钮失败：{error}");
                }
                let handle = app.handle().clone();
                panel.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        pet_controls::dismiss(&handle);
                    }
                });
            }

            if let Some(pet_window) = app.get_webview_window("pet") {
                if let Some(position) = load_pet_window_position(&pet_window) {
                    expect_programmatic_pet_move(position);
                    let _ = pet_window.set_position(position);
                }
                let position_window = pet_window.clone();
                pet_window.on_window_event(move |event| {
                    if let WindowEvent::Moved(position) = event {
                        if !consume_programmatic_pet_move(*position) {
                            pet_controls::dismiss(position_window.app_handle());
                            pet_interaction::moved(&position_window, *position);
                            save_pet_window_position(&position_window, *position);
                        }
                        action_book::follow_pet(position_window.app_handle());
                    }
                });
                let _ = pet_window.show();
                pet_window.on_menu_event(|window, event| match event.id.as_ref() {
                    "pet_passthrough" => {
                        let _ = pet_interaction::set(window.app_handle(), false);
                    }
                    "pet_settings" => {
                        if let Some(w) = window.app_handle().get_webview_window("settings") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "pet_todos" => {
                        if let Some(w) = window.app_handle().get_webview_window("todos") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "pet_history" => {
                        if let Some(w) = window.app_handle().get_webview_window("history") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    _ => {}
                });
            }
            let settings = MenuItem::with_id(app, "settings", "设置", true, None::<&str>)?;
            let history = MenuItem::with_id(app, "history", "历史会话", true, None::<&str>)?;
            let toggle = MenuItem::with_id(app, "toggle", "显示/隐藏桌宠", true, None::<&str>)?;
            let passthrough =
                MenuItem::with_id(app, "passthrough", "切换鼠标穿透", true, None::<&str>)?;
            let reset_position =
                MenuItem::with_id(app, "reset_position", "重置桌宠位置", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
            let menu = Menu::with_items(
                app,
                &[
                    &settings,
                    &history,
                    &toggle,
                    &passthrough,
                    &reset_position,
                    &quit,
                ],
            )?;
            let tray_icon = app.default_window_icon().cloned();
            let mut tray_builder = TrayIconBuilder::new();
            if let Some(icon) = tray_icon {
                tray_builder = tray_builder.icon(icon);
            }
            tray_builder
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "settings" => {
                        if let Some(w) = app.get_webview_window("settings") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "history" => {
                        if let Some(w) = app.get_webview_window("history") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "toggle" => {
                        if let Some(w) = app.get_webview_window("pet") {
                            if w.is_visible().unwrap_or(false) {
                                action_book::close(app);
                                pet_controls::dismiss(app);
                                let _ = w.hide();
                            } else {
                                let _ = w.show();
                                let _ = w.set_focus();
                            }
                        }
                    }
                    "passthrough" => {
                        let _ = pet_interaction::toggle(app);
                    }
                    "reset_position" => {
                        reset_pet_window_position(app);
                    }
                    "quit" => {
                        let handle = app.clone();
                        tauri::async_runtime::spawn(async move {
                            handle.state::<voice_output::VoiceOutputState>().stop();
                            let actions = handle
                                .state::<local_actions::LocalActions>()
                                .inner()
                                .clone();
                            let _ = tokio::task::spawn_blocking(move || actions.shutdown()).await;
                            let voice = handle.state::<gpt_sovits::GptSoVitsState>();
                            gpt_sovits::shutdown(voice.inner()).await;
                            let mcp_state = handle.state::<mcp::McpState>();
                            mcp::shutdown(mcp_state.inner()).await;
                            handle.exit(0);
                        });
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(w) = app.get_webview_window("pet") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                })
                .build(app)?;
            Ok(())
        })
        .invoke_handler(command_handler())
        .build(tauri::generate_context!())
        .expect("运行 RoxyDesktopPet 失败")
        .run(|app, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                app.state::<voice_output::VoiceOutputState>().stop();
                let voice = app.state::<gpt_sovits::GptSoVitsState>();
                tauri::async_runtime::block_on(gpt_sovits::shutdown(voice.inner()));
                app.state::<action_book::ActionBook>().save();
                app.state::<local_actions::LocalActions>().shutdown();
            }
        });
}
