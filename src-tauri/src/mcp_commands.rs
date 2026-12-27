//! MCP 管理命令。数据库写入与连接登记保持同一顺序，等待握手时不占用数据库。
use crate::db::{self, DbState, McpServer};
use crate::mcp::{self, Change, McpServerStatus, McpState, McpToolInfo};
use crate::mcp_config::{self, McpServerRequest};
use tauri::{AppHandle, Emitter, Manager, State};

fn db_error(error: rusqlite::Error) -> String {
    if error.to_string().contains("UNIQUE constraint failed") {
        "已存在同名 MCP 服务器".into()
    } else {
        "MCP 配置读取或保存失败".into()
    }
}

fn get(conn: &rusqlite::Connection, id: i64) -> Result<McpServer, String> {
    db::get_mcp_server(conn, id)
        .map_err(db_error)?
        .ok_or_else(|| "MCP 服务器不存在".into())
}

fn changed(app: &AppHandle, server: McpServer, change: Change) -> McpServerStatus {
    mcp::apply(app, &server, change);
    let _ = app.emit("mcp-servers-changed", server.id);
    mcp::status(&app.state::<McpState>(), server)
}

#[tauri::command]
pub async fn list_mcp_servers(
    state: State<'_, McpState>,
    db_state: State<'_, DbState>,
) -> Result<Vec<McpServerStatus>, String> {
    let conn = db_state.0.lock().await;
    let servers = db::list_mcp_servers(&conn).map_err(db_error)?;
    Ok(servers
        .into_iter()
        .map(|s| mcp::status(&state, s))
        .collect())
}

#[tauri::command]
pub async fn add_mcp_server(
    app: AppHandle,
    db_state: State<'_, DbState>,
    request: McpServerRequest,
) -> Result<McpServerStatus, String> {
    let input = mcp_config::validate(&request, None)?;
    let conn = db_state.0.lock().await;
    let server = db::insert_mcp_server(&conn, &input).map_err(db_error)?;
    Ok(changed(&app, server, Change::Destination))
}

#[tauri::command]
pub async fn update_mcp_server(
    app: AppHandle,
    db_state: State<'_, DbState>,
    id: i64,
    request: McpServerRequest,
) -> Result<McpServerStatus, String> {
    let conn = db_state.0.lock().await;
    let old = get(&conn, id)?;
    let input = mcp_config::validate(&request, Some(&old))?;
    let change = if input.transport == old.transport
        && input.url == old.url
        && input.headers == old.headers
        && input.command == old.command
        && input.args == old.args
        && input.env == old.env
    {
        Change::Metadata
    } else {
        Change::Destination
    };
    db::update_mcp_server(&conn, id, &input).map_err(db_error)?;
    Ok(changed(&app, get(&conn, id)?, change))
}

#[tauri::command]
pub async fn remove_mcp_server(
    app: AppHandle,
    db_state: State<'_, DbState>,
    id: i64,
) -> Result<bool, String> {
    let conn = db_state.0.lock().await;
    let removed = db::delete_mcp_server(&conn, id).map_err(db_error)?;
    if removed {
        mcp::remove(&app.state::<McpState>(), id);
        let _ = app.emit("mcp-servers-changed", id);
    }
    Ok(removed)
}

#[tauri::command]
pub async fn set_mcp_server_enabled(
    app: AppHandle,
    db_state: State<'_, DbState>,
    id: i64,
    enabled: bool,
) -> Result<McpServerStatus, String> {
    let conn = db_state.0.lock().await;
    if !db::set_mcp_server_enabled(&conn, id, enabled).map_err(db_error)? {
        return Err("MCP 服务器不存在".into());
    }
    Ok(changed(&app, get(&conn, id)?, Change::Metadata))
}

#[tauri::command]
pub fn list_mcp_server_tools(state: State<'_, McpState>, id: i64) -> Vec<McpToolInfo> {
    mcp::server_tools(&state, id)
}
