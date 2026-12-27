//! 本地 MCP 随应用启动，远程 MCP 动态连接。注册表只做同步状态变更，网络握手、
//! 工具调用和断开都在锁外运行。用户停用、删除或编辑服务后，不接受旧连接回写。
use crate::db::McpServer;
use crate::mcp_config::{parse_args, parse_headers, parse_pairs};
use rmcp::{
    model::Tool,
    service::RunningService,
    transport::{ConfigureCommandExt, StreamableHttpClientTransport, TokioChildProcess},
    RoleClient, ServiceExt,
};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::oneshot;

const CONNECT_TIMEOUT_STDIO: Duration = Duration::from_secs(30);
const CONNECT_TIMEOUT_REMOTE: Duration = Duration::from_secs(15);
const MAX_TOOLS: usize = 120;

#[derive(Default)]
pub struct McpState {
    inner: Mutex<Registry>,
}

#[derive(Default)]
struct Registry {
    generation: u64,
    servers: BTreeMap<i64, ServerRuntime>,
}

impl McpState {
    fn lock(&self) -> MutexGuard<'_, Registry> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

struct ServerRuntime {
    generation: u64,
    name: String,
    enabled: bool,
    call_timeout: Duration,
    link: Link,
}

struct Connection {
    service: RunningService<RoleClient, ()>,
    tools: Arc<[Tool]>,
}

enum Link {
    Offline,
    Connecting { _stop: oneshot::Sender<()> },
    Ready(Box<Connection>),
    Failed(String),
}

impl ServerRuntime {
    fn ready(&self) -> Option<&Connection> {
        match &self.link {
            Link::Ready(connection) if self.enabled => Some(connection),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct McpServerStatus {
    #[serde(flatten)]
    pub server: McpServer,
    /// "disabled" | "connected" | "pending_restart" | "connecting" | "error"
    pub status: String,
    pub tool_count: usize,
    pub requires_restart: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct McpToolInfo {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone)]
pub struct McpToolEntry {
    pub prefixed_name: String,
    id: i64,
    generation: u64,
    index: usize,
    pub description: String,
    pub input_schema: serde_json::Value,
}

impl McpToolEntry {
    /// OpenAI chat.completions 的 tools 元素。
    pub fn to_openai_tool(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "function",
            "function": {
                "name": self.prefixed_name,
                "description": self.description,
                "parameters": self.input_schema,
            }
        })
    }
}

/// 工具名清洗为 OpenAI 允许的 [a-zA-Z0-9_-]，并限制长度。
fn sanitize(value: &str, max: usize) -> String {
    let mut out: String = value
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    out.truncate(max);
    if out.is_empty() {
        out.push('x');
    }
    out
}

/// 前缀包括连接代数和工具序号。中文名、同名前缀和截断都不会把调用发给另一项工具。
fn prefixed_tool_name(generation: u64, index: usize, server: &str, tool: &str) -> String {
    let mut name = format!(
        "mcp__{generation:x}_{index:x}__{}__{}",
        sanitize(server, 16),
        sanitize(tool, 38)
    );
    name.truncate(64);
    name
}

async fn connect(server: &McpServer) -> Result<Connection, String> {
    match server.transport.as_str() {
        "stdio" => {
            if server.command.trim().is_empty() {
                return Err("本地 MCP 缺少启动命令".into());
            }
            let mut command = tokio::process::Command::new(server.command.trim());
            command
                .args(parse_args(&server.args)?)
                .envs(parse_pairs(&server.env)?);
            // CREATE_NO_WINDOW：避免每个 MCP 子进程弹出控制台窗口。
            #[cfg(windows)]
            command.creation_flags(0x08000000);
            let connect = async {
                let transport = TokioChildProcess::new(command.configure(|_| {}))
                    .map_err(|_| "启动 MCP 子进程失败".to_string())?;
                let service =
                    ().serve(transport)
                        .await
                        .map_err(|_| "MCP 初始化握手失败".to_string())?;
                let tools = service
                    .list_all_tools()
                    .await
                    .map_err(|_| "获取 MCP 工具列表失败".to_string())?;
                Ok::<_, String>(Connection {
                    service,
                    tools: tools.into(),
                })
            };
            tokio::time::timeout(CONNECT_TIMEOUT_STDIO, connect)
                .await
                .map_err(|_| "连接本地 MCP 超时".to_string())?
        }
        "remote" => {
            if !(server.url.starts_with("http://") || server.url.starts_with("https://")) {
                return Err("远程 MCP 地址必须以 http:// 或 https:// 开头".into());
            }
            let custom_headers = parse_headers(&server.headers)?;
            let connect = async {
                // #[non_exhaustive]：先 Default 再改字段。
                let mut config = rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig::default();
                config.uri = server.url.as_str().into();
                config.custom_headers = custom_headers;
                let transport = StreamableHttpClientTransport::from_config(config);
                let service =
                    ().serve(transport)
                        .await
                        .map_err(|_| "连接远程 MCP 失败".to_string())?;
                let tools = service
                    .list_all_tools()
                    .await
                    .map_err(|_| "获取 MCP 工具列表失败".to_string())?;
                Ok::<_, String>(Connection {
                    service,
                    tools: tools.into(),
                })
            };
            tokio::time::timeout(CONNECT_TIMEOUT_REMOTE, connect)
                .await
                .map_err(|_| "连接远程 MCP 超时".to_string())?
        }
        _ => Err("未知的 MCP 类型".into()),
    }
}

struct Pending {
    generation: u64,
    stop: oneshot::Receiver<()>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Change {
    Startup,
    Destination,
    Metadata,
}

impl Registry {
    fn reserve(&mut self, server: &McpServer, change: Change) -> (Option<Link>, Option<Pending>) {
        let timeout = Duration::from_secs(server.timeout_seconds.clamp(1, 3600) as u64);
        if change == Change::Metadata {
            if let Some(entry) = self.servers.get_mut(&server.id) {
                if server.transport == "stdio" || server.enabled == entry.enabled {
                    entry.enabled = server.enabled;
                    entry.name.clone_from(&server.name);
                    entry.call_timeout = timeout;
                    return (None, None);
                }
            }
        }
        self.generation += 1;
        let generation = self.generation;
        let (link, pending) =
            if server.enabled && (change == Change::Startup || server.transport == "remote") {
                let (_stop, stop) = oneshot::channel();
                (
                    Link::Connecting { _stop },
                    Some(Pending { generation, stop }),
                )
            } else {
                (Link::Offline, None)
            };
        let previous = self.servers.insert(
            server.id,
            ServerRuntime {
                generation,
                name: server.name.clone(),
                enabled: server.enabled,
                call_timeout: timeout,
                link,
            },
        );
        (previous.map(|s| s.link), pending)
    }

    fn complete(&mut self, id: i64, generation: u64, result: Link) -> Result<(), Link> {
        match self.servers.get_mut(&id) {
            Some(entry)
                if entry.generation == generation
                    && matches!(entry.link, Link::Connecting { .. }) =>
            {
                entry.link = result;
                Ok(())
            }
            _ => Err(result),
        }
    }
}

async fn close(connection: Connection) {
    if !matches!(
        tokio::time::timeout(Duration::from_secs(2), connection.service.cancel()).await,
        Ok(Ok(_))
    ) {
        log_warn!("MCP 连接未能正常关闭");
    }
}

fn retire(link: Link) {
    if let Link::Ready(connection) = link {
        tauri::async_runtime::spawn(close(*connection));
    }
    // 如果仍在连接，丢弃发送端会中止握手。
}

/// 调用方在写入数据库后按相同顺序登记变更。此处不等待网络或子进程。
pub fn apply(app: &AppHandle, server: &McpServer, change: Change) {
    let state = app.state::<McpState>();
    let (previous, pending) = state.lock().reserve(server, change);
    if let Some(link) = previous {
        retire(link);
    }
    let Some(Pending { generation, stop }) = pending else {
        return;
    };
    let app = app.clone();
    let server = server.clone();
    tauri::async_runtime::spawn(async move {
        let result = tokio::select! {
            biased;
            _=stop=>return,
            result=connect(&server)=>match result {
                Ok(connection)=>Link::Ready(Box::new(connection)),
                Err(error)=>Link::Failed(error),
            }
        };
        let state = app.state::<McpState>();
        let installed = state.lock().complete(server.id, generation, result);
        if let Err(stale) = installed {
            retire(stale);
        } else {
            let _ = app.emit("mcp-servers-changed", server.id);
        }
    });
}

pub fn bootstrap(app: AppHandle, servers: Vec<McpServer>) {
    for server in servers.into_iter().filter(|s| s.enabled) {
        apply(&app, &server, Change::Startup);
    }
}

pub fn remove(state: &McpState, id: i64) {
    let old = state.lock().servers.remove(&id);
    if let Some(entry) = old {
        retire(entry.link);
    }
}

pub async fn shutdown(state: &McpState) {
    let entries = std::mem::take(&mut state.lock().servers);
    let mut closing = tokio::task::JoinSet::new();
    for entry in entries.into_values() {
        if let Link::Ready(connection) = entry.link {
            closing.spawn(close(*connection));
        }
    }
    while closing.join_next().await.is_some() {}
    log_info!("所有 MCP 连接已关闭");
}

struct Catalog {
    id: i64,
    generation: u64,
    name: String,
    tools: Arc<[Tool]>,
}

fn catalog(state: &McpState) -> Vec<Catalog> {
    state
        .lock()
        .servers
        .iter()
        .filter_map(|(&id, s)| {
            let tools = s.ready()?.tools.clone();
            Some(Catalog {
                id,
                generation: s.generation,
                name: s.name.clone(),
                tools,
            })
        })
        .collect()
}

/// 主会话只拿一小段可用能力说明，不复制工具参数。
pub fn capability_summary(state: &McpState) -> Vec<String> {
    let entries = catalog(state);
    entries
        .iter()
        .flat_map(|entry| {
            entry.tools.iter().map(move |tool| {
                let title = tool
                    .description
                    .as_deref()
                    .unwrap_or_default()
                    .lines()
                    .next()
                    .unwrap_or_default();
                format!(
                    "- {} / {} {}",
                    entry.name.chars().take(32).collect::<String>(),
                    tool.name.chars().take(40).collect::<String>(),
                    title.chars().take(72).collect::<String>()
                )
            })
        })
        .take(24)
        .collect()
}

pub fn available_tools(state: &McpState) -> Vec<McpToolEntry> {
    let entries = catalog(state);
    entries
        .iter()
        .flat_map(|entry| {
            entry.tools.iter().enumerate().map(move |(index, tool)| {
                let description = tool
                    .description
                    .as_deref()
                    .unwrap_or_default()
                    .chars()
                    .take(800)
                    .collect::<String>();
                McpToolEntry {
                    prefixed_name: prefixed_tool_name(
                        entry.generation,
                        index,
                        &entry.name,
                        tool.name.as_ref(),
                    ),
                    id: entry.id,
                    generation: entry.generation,
                    index,
                    description: format!("[{}] {description}", entry.name),
                    input_schema: serde_json::Value::Object(tool.input_schema.as_ref().clone()),
                }
            })
        })
        .take(MAX_TOOLS)
        .collect()
}

pub async fn call_tool(
    state: &McpState,
    tool: &McpToolEntry,
    args: serde_json::Value,
) -> Result<String, String> {
    let (peer, name, timeout) = {
        let registry = state.lock();
        let entry = registry
            .servers
            .get(&tool.id)
            .filter(|s| s.generation == tool.generation)
            .ok_or("MCP 服务已变更")?;
        let connection = entry.ready().ok_or("MCP 服务未启用")?;
        let name = connection
            .tools
            .get(tool.index)
            .ok_or("MCP 工具不可用")?
            .name
            .to_string();
        (connection.service.peer().clone(), name, entry.call_timeout)
    };
    let serde_json::Value::Object(arguments) = args else {
        return Err("MCP 工具参数必须是对象".into());
    };
    let params = rmcp::model::CallToolRequestParams::new(name).with_arguments(arguments);
    let result = tokio::time::timeout(timeout, peer.call_tool(params))
        .await
        .map_err(|_| format!("MCP 工具未在 {} 秒内返回", timeout.as_secs()))?
        .map_err(|_| "MCP 调用失败，请检查服务和请求参数")?;
    if result.is_error == Some(true) {
        return Err("MCP 服务返回错误，请核对参数和权限".into());
    }
    let mut text = result
        .content
        .iter()
        .filter_map(|block| block.as_text().map(|t| t.text.as_str()))
        .collect::<Vec<_>>()
        .join("\n");
    if text.trim().is_empty() {
        text = result
            .structured_content
            .map(|value| value.to_string())
            .unwrap_or_else(|| "（无文本结果）".into());
    }
    Ok(text.chars().take(4000).collect())
}

pub fn status(state: &McpState, server: McpServer) -> McpServerStatus {
    let registry = state.lock();
    let entry = registry.servers.get(&server.id);
    let (status, tool_count, error) = if !server.enabled {
        ("disabled", 0, None)
    } else {
        match entry.map(|e| &e.link) {
            Some(Link::Ready(connection)) => ("connected", connection.tools.len(), None),
            Some(Link::Connecting { .. }) => ("connecting", 0, None),
            Some(Link::Failed(error)) => ("error", 0, Some(error.clone())),
            _ => ("pending_restart", 0, None),
        }
    };
    McpServerStatus {
        server,
        status: status.into(),
        tool_count,
        requires_restart: status == "pending_restart",
        error,
    }
}

pub fn server_tools(state: &McpState, id: i64) -> Vec<McpToolInfo> {
    let tools = state
        .lock()
        .servers
        .get(&id)
        .and_then(ServerRuntime::ready)
        .map(|s| s.tools.clone());
    let Some(tools) = tools else {
        return Vec::new();
    };
    tools
        .iter()
        .map(|tool| McpToolInfo {
            name: tool.name.to_string(),
            description: tool
                .description
                .as_deref()
                .unwrap_or_default()
                .chars()
                .take(1000)
                .collect(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_names_remain_unique_after_cleaning_and_truncation() {
        let a = prefixed_tool_name(u64::MAX, 0, "通知服务", &"查".repeat(200));
        let b = prefixed_tool_name(u64::MAX, 1, "通知服务", &"找".repeat(200));
        let c = prefixed_tool_name(2, 0, "其他服务", &"查".repeat(200));
        assert_ne!(a, b);
        assert_ne!(a, c);
        assert!(a.len() <= 64 && a.is_ascii());
    }

    #[test]
    fn old_handshake_cannot_restore_removed_or_disabled_service() {
        let mut registry = Registry::default();
        let mut s = McpServer {
            id: 1,
            name: "示例".into(),
            transport: "remote".into(),
            enabled: true,
            timeout_seconds: 30,
            command: String::new(),
            args: String::new(),
            env: String::new(),
            url: "https://example.test".into(),
            headers: String::new(),
            created_at: 1,
            updated_at: 1,
        };
        let mut first = registry.reserve(&s, Change::Startup).1.unwrap();
        s.enabled = false;
        drop(registry.reserve(&s, Change::Metadata));
        assert!(matches!(
            first.stop.try_recv(),
            Err(oneshot::error::TryRecvError::Closed)
        ));
        assert!(registry
            .complete(1, first.generation, Link::Failed("过时".into()))
            .is_err());
        s.enabled = true;
        let fresh = registry.reserve(&s, Change::Metadata).1.unwrap();
        assert!(registry
            .complete(1, first.generation, Link::Offline)
            .is_err());
        assert!(registry
            .complete(1, fresh.generation, Link::Failed("测试".into()))
            .is_ok());
        registry.servers.remove(&1);
        assert!(registry
            .complete(1, fresh.generation, Link::Offline)
            .is_err());
        assert!(registry.servers.is_empty());
    }
}
