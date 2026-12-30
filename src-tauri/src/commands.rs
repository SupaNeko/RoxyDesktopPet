use crate::db::{self, AppSettings, DbState, Message};
use tauri::{AppHandle, Emitter, Manager, State};

/// 历史会话页：分页查询主会话（用户输入 + 主会话回复 + AI 主动消息/提醒），before 为上一页最旧一条的 created_at。
#[tauri::command]
pub async fn list_main_session_history(
    db_state: State<'_, DbState>,
    before: Option<i64>,
    before_id: Option<String>,
    limit: u32,
) -> Result<Vec<Message>, String> {
    let conn = db_state.0.lock().await;
    db::list_main_session_messages(&conn, before, before_id.as_deref(), limit)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_todos(db_state: State<'_, DbState>) -> Result<Vec<db::Todo>, String> {
    let conn = db_state.0.lock().await;
    db::list_pending_todos(&conn).map_err(|e| e.to_string())
}

/// 消耗统计页查询：按分类返回今日/累计的调用次数与 token 用量。
#[tauri::command]
pub async fn get_usage_stats(
    db_state: State<'_, DbState>,
) -> Result<Vec<db::UsageSummary>, String> {
    let conn = db_state.0.lock().await;
    db::summarize_usage(&conn, db::local_day_start()).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_todo(
    app: AppHandle,
    db_state: State<'_, DbState>,
    id: String,
) -> Result<bool, String> {
    let mut conn = db_state.0.lock().await;
    let removed = db::delete_todo(&mut conn, &id).map_err(|e| e.to_string())?;
    drop(conn);
    if removed {
        let _ = app.emit("todos-changed", ());
    }
    Ok(removed)
}

#[tauri::command]
pub fn show_pet_menu(app: AppHandle, x: f64, y: f64) -> Result<(), String> {
    crate::pet_controls::dismiss(&app);
    let pet = app
        .get_webview_window("pet")
        .ok_or_else(|| "桌宠窗口不存在".to_string())?;
    let menu = app
        .get_webview_window("pet-menu")
        .ok_or_else(|| "右键菜单窗口不存在".to_string())?;
    let pet_position = pet.outer_position().map_err(|e| e.to_string())?;
    let scale = pet.scale_factor().map_err(|e| e.to_string())?;
    let menu_size = menu.outer_size().map_err(|e| e.to_string())?;

    let mut target_x = pet_position.x + (x * scale).round() as i32 - (4.0 * scale).round() as i32;
    let mut target_y = pet_position.y + (y * scale).round() as i32 - menu_size.height as i32;
    if let Some(monitor) = pet.current_monitor().map_err(|e| e.to_string())? {
        let origin = monitor.position();
        let size = monitor.size();
        let max_x = origin.x + size.width as i32 - menu_size.width as i32;
        let max_y = origin.y + size.height as i32 - menu_size.height as i32;
        target_x = target_x.clamp(origin.x, max_x.max(origin.x));
        target_y = target_y.clamp(origin.y, max_y.max(origin.y));
    }

    menu.set_position(tauri::PhysicalPosition::new(target_x, target_y))
        .map_err(|e| e.to_string())?;
    menu.show().map_err(|e| e.to_string())?;
    menu.set_focus().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn open_app_window(app: AppHandle, label: String) -> Result<(), String> {
    if !matches!(label.as_str(), "settings" | "todos" | "history" | "usage") {
        return Err("不允许打开该窗口".into());
    }
    let window = app
        .get_webview_window(&label)
        .ok_or_else(|| format!("窗口不存在：{label}"))?;
    window.show().map_err(|e| e.to_string())?;
    window.set_focus().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_tool_hook_support(
    db_state: State<'_, DbState>,
) -> Result<Vec<crate::tool_hook_config::ToolHookToolInfo>, String> {
    let conn = db_state.0.lock().await;
    let settings = db::get_settings(&conn).map_err(|e| e.to_string())?;
    Ok(crate::tool_hook_config::list_supported(&settings))
}

#[tauri::command]
pub async fn write_tool_hook_config(
    db_state: State<'_, DbState>,
    tool: String,
    item: String,
) -> Result<crate::tool_hook_config::ToolHookStatus, String> {
    let conn = db_state.0.lock().await;
    let settings = db::get_settings(&conn).map_err(|e| e.to_string())?;
    drop(conn);
    crate::tool_hook_config::write(&tool, &item, &settings)
}

#[tauri::command]
pub async fn remove_tool_hook_config(
    db_state: State<'_, DbState>,
    tool: String,
    item: String,
) -> Result<crate::tool_hook_config::ToolHookStatus, String> {
    let conn = db_state.0.lock().await;
    let settings = db::get_settings(&conn).map_err(|e| e.to_string())?;
    drop(conn);
    crate::tool_hook_config::remove(&tool, &item, &settings)
}

#[tauri::command]
pub async fn test_tool_hook(app: AppHandle, tool: String) -> Result<(), String> {
    crate::tool_hook::test_event(&app, &tool).await
}

/// 系统感知命令：逐项检查授权开关，未授权时拒绝读取。
async fn require_permission(
    db_state: &DbState,
    pick: fn(&AppSettings) -> bool,
) -> Result<(), String> {
    let enabled = {
        let conn = db_state.0.lock().await;
        let settings = db::get_settings(&conn).map_err(|e| e.to_string())?;
        pick(&settings)
    };
    if enabled {
        Ok(())
    } else {
        Err("该功能未授权，请在「设置 → 系统感知」中开启对应开关".into())
    }
}

#[tauri::command]
pub async fn get_taskbar_apps(
    db_state: State<'_, DbState>,
) -> Result<Vec<crate::system_monitor::TaskbarApp>, String> {
    require_permission(db_state.inner(), |s| s.taskbar_apps_enabled).await?;
    tauri::async_runtime::spawn_blocking(crate::system_monitor::taskbar_apps)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_hardware_stats(
    db_state: State<'_, DbState>,
) -> Result<crate::system_monitor::HardwareStats, String> {
    require_permission(db_state.inner(), |s| s.system_status_enabled).await?;
    tauri::async_runtime::spawn_blocking(crate::system_monitor::hardware_stats)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_now_playing(
    db_state: State<'_, DbState>,
) -> Result<Option<crate::media_control::NowPlaying>, String> {
    require_permission(db_state.inner(), |s| s.now_playing_enabled).await?;
    crate::media_control::now_playing().await
}
