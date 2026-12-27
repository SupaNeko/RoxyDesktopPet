//! 所有 Chat Completions 共用连接池、超时、用量统计和 JSON 解析。
//! 服务端错误正文可能回显请求和密钥，错误信息只保留状态码与错误类型。
use crate::{usage, ModelConfig};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::{sync::OnceLock, time::Duration};

const MAX_RESPONSE: usize = 4 * 1024 * 1024;

pub fn client() -> Result<&'static reqwest::Client, String> {
    static CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(45))
                .build()
                .map_err(|_| "无法初始化网络客户端".to_string())
        })
        .as_ref()
        .map_err(Clone::clone)
}

pub async fn complete(
    model: &ModelConfig,
    body: Value,
    category: &'static str,
) -> Result<Value, String> {
    if model.api_key.trim().is_empty() {
        return Err("请在 .env 中配置 DEEPSEEK_API_KEY".into());
    }
    let mut response = client()?
        .post(format!(
            "{}/chat/completions",
            model.base_url.trim_end_matches('/')
        ))
        .bearer_auth(&model.api_key)
        .json(&body)
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                "模型请求超时"
            } else if e.is_connect() {
                "无法连接模型服务"
            } else {
                "模型请求失败，请检查地址和网络"
            }
        })?;
    if !response.status().is_success() {
        return Err(format!("模型服务返回 HTTP {}", response.status().as_u16()));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "读取模型响应失败")? {
        if bytes.len().saturating_add(chunk.len()) > MAX_RESPONSE {
            return Err("模型响应过大".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    let mut value: Value = serde_json::from_slice(&bytes).map_err(|_| "模型响应不是合法 JSON")?;
    usage::record_chat_response(category, &value).await;
    value
        .pointer_mut("/choices/0/message")
        .filter(|v| v.is_object())
        .map(Value::take)
        .ok_or_else(|| "模型没有返回有效消息".into())
}

/// 容忍说明文字和 Markdown 代码围栏；绝不截取逆序区间或把格式错误当成空参数。
pub fn json_object<T: DeserializeOwned>(text: &str) -> Result<T, String> {
    let start = text.find('{').ok_or("模型响应缺少 JSON 对象")?;
    let end = text
        .rfind('}')
        .filter(|&end| end > start)
        .ok_or("模型响应中的 JSON 不完整")?;
    serde_json::from_str(&text[start..=end]).map_err(|e| {
        format!(
            "模型 JSON 字段或格式无效（第 {} 行，第 {} 列）",
            e.line(),
            e.column()
        )
    })
}

pub fn arguments(value: &Value) -> Result<Value, String> {
    match value {
        Value::String(text) => {
            let raw = text.trim();
            let raw = if let Some(fence) = ["```", "~~~"]
                .into_iter()
                .find(|fence| raw.starts_with(fence))
            {
                let body = raw
                    .strip_prefix(fence)
                    .and_then(|s| s.strip_suffix(fence))
                    .ok_or("工具参数的代码围栏不完整")?
                    .trim();
                body.strip_prefix("json")
                    .or_else(|| body.strip_prefix("JSON"))
                    .unwrap_or(body)
                    .trim()
            } else {
                raw
            };
            serde_json::from_str::<Value>(raw)
                .ok()
                .filter(Value::is_object)
                .ok_or_else(|| "工具参数应是完整的 JSON 对象".into())
        }
        Value::Object(_) => Ok(value.clone()),
        _ => Err("工具参数必须是 JSON 对象".into()),
    }
}

pub fn text(message: &Value) -> Result<&str, String> {
    message
        .get("content")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "模型没有返回文本".into())
}

pub fn tool_call(call: &Value) -> Result<(&str, &str, Value), String> {
    let id = call["id"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or("工具调用缺少 id")?;
    let name = call["function"]["name"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or("工具调用缺少名称")?;
    let args = arguments(&call["function"]["arguments"])?;
    Ok((id, name, args))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn accepts_fenced_unicode_and_structured_arguments() {
        let expected = json!({"名称":"例子"});
        assert_eq!(
            json_object::<Value>("说明\n~~~json\n{\"名称\":\"例子\"}\n~~~").unwrap(),
            expected
        );
        assert_eq!(arguments(&expected).unwrap(), expected);
        let call = json!({"id":"a","function":{"name":"list_todos","arguments":"{}"}});
        assert_eq!(tool_call(&call).unwrap(), ("a", "list_todos", json!({})));
    }

    #[test]
    fn malformed_or_missing_arguments_do_not_trigger_tools() {
        for text in ["}{", "字符串}后{", "{", "[]", "null", "私密内容 {private}"] {
            let error = json_object::<Value>(text).unwrap_err();
            assert!(!error.contains("private"));
        }
        assert!(tool_call(&json!({"id":"a","function":{"name":"list_todos"}})).is_err());
        assert!(arguments(&json!([1])).is_err());
        assert!(arguments(&json!("[{}]")).is_err());
        assert!(arguments(&json!("{}{}")).is_err());
        assert!(arguments(&json!("not valid {}")).is_err());
        assert_eq!(arguments(&json!("~~~json\n{}\n~~~")).unwrap(), json!({}));
    }
}

#[cfg(test)]
pub(crate) mod fixture {
    use crate::ModelConfig;
    use serde_json::{json, Value};
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// 只监听随机回环端口，全程用临时数据库和假凭据。每个响应恰好消费一次 HTTP 请求。
    pub(crate) async fn mock(
        responses: Vec<Value>,
    ) -> (ModelConfig, tokio::task::JoinHandle<Vec<Value>>) {
        mock_with_pause(responses, None).await
    }

    /// 指定的请求已到达服务器后暂停响应，直到另一个独立请求完成。用来验证主聊天不会排在后台任务后面。
    pub(crate) async fn mock_with_pause(
        responses: Vec<Value>,
        pause: Option<(usize, std::sync::Arc<tokio::sync::Notify>)>,
    ) -> (ModelConfig, tokio::task::JoinHandle<Vec<Value>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let mut requests = Vec::new();
            let mut pending: Option<(tokio::net::TcpStream, String)> = None;
            for message in responses {
                let (mut stream, _) = tokio::time::timeout(
                    Duration::from_secs(if cfg!(feature = "desktop-smoke") {
                        45
                    } else {
                        8
                    }),
                    listener.accept(),
                )
                .await
                .unwrap()
                .unwrap();
                let mut bytes = Vec::new();
                let mut buf = [0u8; 2048];
                loop {
                    let len = stream.read(&mut buf).await.unwrap();
                    assert!(len > 0);
                    bytes.extend_from_slice(&buf[..len]);
                    if let Some(i) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                        let headers = String::from_utf8_lossy(&bytes[..i]).to_ascii_lowercase();
                        let length: usize = headers
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length: "))
                            .unwrap()
                            .parse()
                            .unwrap();
                        if bytes.len() >= i + 4 + length {
                            requests.push(
                                serde_json::from_slice(&bytes[i + 4..i + 4 + length]).unwrap(),
                            );
                            break;
                        }
                    }
                }
                let body=json!({"choices":[{"message":message}],"usage":{"prompt_tokens":10,"completion_tokens":6}}).to_string();
                let response=format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body);
                if let Some((_, ready)) = pause.as_ref().filter(|(n, _)| *n == requests.len()) {
                    pending = Some((stream, response));
                    ready.notify_one();
                    continue;
                }
                stream.write_all(response.as_bytes()).await.unwrap();
                if let Some((mut held, reply)) = pending.take() {
                    held.write_all(reply.as_bytes()).await.unwrap();
                }
            }
            requests
        });
        (
            ModelConfig {
                base_url: format!("http://{addr}"),
                api_key: "fake".into(),
                model: "test".into(),
            },
            task,
        )
    }
}
