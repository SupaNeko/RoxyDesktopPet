//! MCP 配置在这里完成解析、凭据遮盖和保存前的校验。连接层只接收校验后的值。
use crate::db::{McpServer, McpServerInput};
use reqwest::{
    header::{HeaderName, HeaderValue},
    Url,
};
use serde::{Deserialize, Serializer};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

const MASK: &str = "••••••";
const MASKED_ARGS: &str = r#"["••••••"]"#;

#[derive(Deserialize)]
#[serde(default)]
pub struct McpServerRequest {
    pub name: String,
    pub transport: String,
    pub command: String,
    pub args: String,
    pub env: String,
    pub url: String,
    pub headers: String,
    pub timeout_seconds: u32,
    pub config_json: String,
}

impl Default for McpServerRequest {
    fn default() -> Self {
        Self {
            name: String::new(),
            transport: "remote".into(),
            command: String::new(),
            args: String::new(),
            env: String::new(),
            url: String::new(),
            headers: String::new(),
            timeout_seconds: 120,
            config_json: String::new(),
        }
    }
}

#[derive(Deserialize)]
struct Imported {
    name: Option<String>,
    url: Option<String>,
    command: Option<String>,
    args: Option<Vec<String>>,
    env: Option<serde_json::Map<String, Value>>,
    headers: Option<serde_json::Map<String, Value>>,
    #[serde(alias = "timeout")]
    timeout_seconds: Option<u32>,
}

fn to_lines(entries: Option<serde_json::Map<String, Value>>) -> Result<String, String> {
    let mut lines = Vec::new();
    for (key, value) in entries.unwrap_or_default() {
        let value = match value {
            Value::String(text) => text,
            Value::Number(_) | Value::Bool(_) => value.to_string(),
            _ => return Err("环境变量和请求头的值应为字符串、数字或布尔值".into()),
        };
        if key.contains(['\n', '\r', '='])
            || key.trim().starts_with('#')
            || value.contains(['\n', '\r'])
        {
            return Err("环境变量和请求头应为单行键值".into());
        }
        lines.push(format!("{key}={value}"));
    }
    Ok(lines.join("\n"))
}

fn parse_mcp_config_json(raw: &str) -> Result<McpServerInput, String> {
    let json: Value = serde_json::from_str(raw.trim())
        .map_err(|e| format!("JSON 格式错误，第 {} 行第 {} 列", e.line(), e.column()))?;
    let (key, server) = if let Some(group) = json.get("mcpServers") {
        let mut entries = group
            .as_object()
            .filter(|m| m.len() == 1)
            .ok_or("请在 mcpServers 中提供一个服务器配置")?
            .iter();
        let (key, server) = entries.next().ok_or("mcpServers 为空")?;
        (Some(key.clone()), server.clone())
    } else {
        (None, json)
    };
    if !server.is_object() {
        return Err("MCP 配置应为一个对象".into());
    }
    let input: Imported = serde_json::from_value(server)
        .map_err(|_| "MCP 字段类型无效，请检查 args 字符串数组、请求头、环境变量和整数超时")?;
    let name = input
        .name
        .filter(|s| !s.trim().is_empty())
        .or(key)
        .unwrap_or_default()
        .trim()
        .into();
    let transport = match (&input.url, &input.command) {
        (Some(_), None) => "remote",
        (None, Some(_)) => "stdio",
        _ => return Err("JSON 中请提供 url 或 command，两者只能选一项".into()),
    };
    let args = match input.args {
        Some(values) => serde_json::to_string(&values).map_err(|_| "无法解析命令参数")?,
        None => String::new(),
    };
    Ok(McpServerInput {
        name,
        transport: transport.into(),
        command: input.command.unwrap_or_default().trim().into(),
        args,
        env: to_lines(input.env)?,
        headers: to_lines(input.headers)?,
        url: input.url.unwrap_or_default().trim().into(),
        timeout_seconds: input.timeout_seconds.unwrap_or(120),
    })
}

/// JSON 数组可完整保留含空格的参数。兼容旧版本按空白拆分的普通文本。
pub fn parse_args(raw: &str) -> Result<Vec<String>, String> {
    let raw = raw.trim();
    if raw.contains('\0') {
        return Err("命令参数不能包含空字符".into());
    }
    if raw.starts_with('[') {
        serde_json::from_str::<Vec<String>>(raw)
            .ok()
            .filter(|items| items.iter().all(|s| !s.contains('\0')))
            .ok_or_else(|| "命令参数应为 JSON 字符串数组".into())
    } else {
        Ok(raw.split_whitespace().map(String::from).collect())
    }
}

fn lines(raw: &str) -> impl Iterator<Item = &str> {
    raw.lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
}

pub fn parse_pairs(raw: &str) -> Result<Vec<(String, String)>, String> {
    let mut seen = HashSet::new();
    lines(raw)
        .enumerate()
        .map(|(idx, line)| {
            let (k, v) = line
                .split_once('=')
                .ok_or_else(|| format!("第 {} 个配置项应为 KEY=VALUE", idx + 1))?;
            let (k, v) = (k.trim(), v.trim());
            if k.is_empty()
                || k.chars().any(char::is_control)
                || v.contains(['\0', '\r'])
                || !seen.insert(k.to_ascii_lowercase())
            {
                return Err(format!("第 {} 个配置项键名重复或格式无效", idx + 1));
            }
            Ok((k.into(), v.into()))
        })
        .collect()
}

pub fn parse_headers(raw: &str) -> Result<HashMap<HeaderName, HeaderValue>, String> {
    parse_pairs(raw)?
        .into_iter()
        .map(|(name, value)| {
            let key = HeaderName::from_bytes(name.as_bytes()).map_err(|_| "请求头名称无效")?;
            let mut value = HeaderValue::from_str(&value).map_err(|_| "请求头的值无效")?;
            value.set_sensitive(true);
            Ok((key, value))
        })
        .collect()
}

pub fn hide_values<S: Serializer>(raw: &str, serializer: S) -> Result<S::Ok, S::Error> {
    let masked = lines(raw)
        .filter_map(|s| s.split_once('='))
        .map(|(key, _)| format!("{}={MASK}", key.trim()))
        .collect::<Vec<_>>()
        .join("\n");
    serializer.serialize_str(&masked)
}

pub fn hide_args<S: Serializer>(raw: &str, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(if raw.trim().is_empty() || raw == "[]" {
        raw
    } else {
        MASKED_ARGS
    })
}

fn masked_url(raw: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }
    // URL 中的路径、查询串和用户信息都可能含有令牌。
    match Url::parse(raw) {
        Ok(url) if url.has_host() && matches!(url.scheme(), "http" | "https") => {
            format!("{}/{MASK}", url.origin().ascii_serialization())
        }
        _ => MASK.into(),
    }
}

pub fn hide_url<S: Serializer>(raw: &str, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&masked_url(raw))
}

const NEW_CREDENTIALS: &str = "连接目标或字段已改变，请重新填写原先隐藏的参数与凭据";

fn restore_pairs(raw: &str, previous: Option<&str>) -> Result<String, String> {
    let previous: HashMap<_, _> = parse_pairs(previous.unwrap_or_default())
        .unwrap_or_default()
        .into_iter()
        .collect();
    let mut restored = Vec::new();
    for (key, mut value) in parse_pairs(raw)? {
        if value == MASK {
            value = previous.get(&key).ok_or(NEW_CREDENTIALS)?.clone();
        } else if value.contains(MASK) {
            return Err(NEW_CREDENTIALS.into());
        }
        restored.push(format!("{key}={value}"));
    }
    Ok(restored.join("\n"))
}

pub fn validate(
    request: &McpServerRequest,
    original: Option<&McpServer>,
) -> Result<McpServerInput, String> {
    let mut input = if request.config_json.trim().is_empty() {
        McpServerInput {
            name: request.name.trim().into(),
            transport: request.transport.trim().into(),
            command: request.command.trim().into(),
            args: request.args.trim().into(),
            env: request.env.trim().into(),
            url: request.url.trim().into(),
            headers: request.headers.trim().into(),
            timeout_seconds: request.timeout_seconds,
        }
    } else {
        parse_mcp_config_json(&request.config_json)?
    };
    if input.name.is_empty()
        || input.name.chars().any(char::is_control)
        || input.name.chars().count() > 80
    {
        return Err("名称需为 1 至 80 个字符，请填写 name 或使用 mcpServers 包装".into());
    }
    if !(1..=3600).contains(&input.timeout_seconds) {
        return Err("工具调用超时应为 1 至 3600 秒".into());
    }
    let previous = original.filter(|old| old.transport == input.transport);
    match input.transport.as_str() {
        "remote" => {
            input.command.clear();
            input.args.clear();
            input.env.clear();
            if input.url.contains(MASK) {
                input.url = previous
                    .filter(|s| masked_url(&s.url) == input.url)
                    .ok_or(NEW_CREDENTIALS)?
                    .url
                    .clone();
            }
            let url = Url::parse(&input.url).map_err(|_| "远程 MCP 地址无效")?;
            if !url.has_host()
                || !matches!(url.scheme(), "http" | "https")
                || input.url.chars().any(char::is_control)
            {
                return Err("远程 MCP 需要完整的 HTTP 或 HTTPS 地址".into());
            }
            input.headers = restore_pairs(
                &input.headers,
                previous
                    .filter(|s| s.url == input.url)
                    .map(|s| s.headers.as_str()),
            )?;
            parse_headers(&input.headers)?;
        }
        "stdio" => {
            input.url.clear();
            input.headers.clear();
            if input.command.is_empty() || input.command.chars().any(char::is_control) {
                return Err("请填写有效的本地 MCP 启动命令".into());
            }
            let same_command = previous.filter(|s| s.command == input.command);
            if input.args.contains(MASK) {
                input.args = same_command
                    .filter(|s| !s.args.is_empty() && input.args == MASKED_ARGS)
                    .ok_or(NEW_CREDENTIALS)?
                    .args
                    .clone();
            }
            let args = parse_args(&input.args)?;
            let unchanged = same_command.filter(|s| parse_args(&s.args).is_ok_and(|v| v == args));
            input.env = restore_pairs(&input.env, unchanged.map(|s| s.env.as_str()))?;
        }
        _ => return Err("请选择本地命令或远程服务".into()),
    }
    Ok(input)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_remote_json_with_headers() {
        let input = parse_mcp_config_json(
            r#"{
  "url": "https://mcp-weather.caiyunapp.com/mcp",
  "headers": { "X-Caiyun-API-Key": "YOUR_KEY" }
}"#,
        )
        .unwrap();
        assert_eq!(input.transport, "remote");
        assert_eq!(input.url, "https://mcp-weather.caiyunapp.com/mcp");
        assert_eq!(input.headers, "X-Caiyun-API-Key=YOUR_KEY");
        // 缺名称时走校验报错
        assert!(validate(
            &McpServerRequest {
                name: String::new(),
                transport: "remote".into(),
                command: String::new(),
                args: String::new(),
                env: String::new(),
                url: String::new(),
                headers: String::new(),
                timeout_seconds: 120,
                config_json: r#"{"url":"https://a.com/mcp"}"#.into(),
            },
            None
        )
        .is_err());
    }

    #[test]
    fn parses_mcpservers_wrapper_and_stdio_json() {
        let input = parse_mcp_config_json(
            r#"{"mcpServers":{"filesystem":{"command":"npx","args":["-y","@modelcontextprotocol/server-filesystem","D:\\work dir"],"env":{"FOO":"bar"}}}}"#,
        )
        .unwrap();
        assert_eq!(input.name, "filesystem");
        assert_eq!(input.transport, "stdio");
        assert_eq!(input.command, "npx");
        // args 保留为 JSON 数组，含空格参数不丢失
        assert!(input.args.starts_with('['));
        assert!(input.args.contains("work dir"));
        let parsed: Vec<String> = serde_json::from_str(&input.args).unwrap();
        assert_eq!(
            parsed,
            vec![
                "-y",
                "@modelcontextprotocol/server-filesystem",
                "D:\\work dir"
            ]
        );
        assert_eq!(input.env, "FOO=bar");
    }

    fn server(
        transport: &str,
        command: &str,
        args: &str,
        env: &str,
        url: &str,
        headers: &str,
    ) -> McpServer {
        McpServer {
            id: 1,
            name: "天气".into(),
            transport: transport.into(),
            command: command.into(),
            args: args.into(),
            env: env.into(),
            url: url.into(),
            headers: headers.into(),
            timeout_seconds: 120,
            enabled: true,
            created_at: 1,
            updated_at: 2,
        }
    }

    #[test]
    fn masks_secrets_and_never_reuses_them_across_destinations() {
        let old = server(
            "remote",
            "",
            "",
            "",
            "https://weather.test/private-key?auth=token",
            "X-Auth=private-key==",
        );
        let json = serde_json::to_string(&old).unwrap();
        assert!(!json.contains("private-key") && !json.contains("token"));
        let mut request: McpServerRequest = serde_json::from_str(&json).unwrap();
        let accepted = validate(&request, Some(&old)).unwrap();
        assert_eq!(accepted.headers, old.headers);
        assert_eq!(accepted.url, old.url);
        assert!(validate(&request, None).is_err());
        request.url = "https://weather.test/other".into();
        assert!(validate(&request, Some(&old)).is_err());
        request.headers = "X-Auth=replaced".into();
        assert!(validate(&request, Some(&old)).is_ok());
        let stdio = server(
            "stdio",
            "python",
            r#"["a b", "private-key"]"#,
            "KEY=private-key",
            "",
            "",
        );
        let json = serde_json::to_string(&stdio).unwrap();
        assert!(!json.contains("private-key"));
        let mut request: McpServerRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(validate(&request, Some(&stdio)).unwrap().args, stdio.args);
        request.args = "other".into();
        assert!(validate(&request, Some(&stdio)).is_err());
        request.env.clear();
        assert!(validate(&request, Some(&stdio)).is_ok());
    }

    #[test]
    fn rejects_ambiguous_servers_bad_types_and_header_injection() {
        for raw in [
            r#"{"name":"n","url":"https://host","timeout":4294967297}"#,
            r#"{"name":"n","url":"https://host","command":"tool"}"#,
            r#"{"name":"n","command":"tool","args":[true]}"#,
            r#"{"name":"n","url":"https://host","headers":{"X":"a\nY=secret"}}"#,
            r#"{"name":"n","url":"https://host","headers":{"X":"a","x":"b"}}"#,
            r#"{"mcpServers":{"a":{"url":"https://a"},"b":{"url":"https://b"}}}"#,
        ] {
            let request = McpServerRequest {
                config_json: raw.into(),
                ..Default::default()
            };
            assert!(!validate(&request, None).unwrap_err().contains("secret"));
        }
        assert!(!parse_pairs("private-key")
            .unwrap_err()
            .contains("private-key"));
    }
}
