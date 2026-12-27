use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 64 * 1024;

pub type EventHandler = Arc<dyn Fn(String, String) + Send + Sync>;

/// 绑定 127.0.0.1:<port>，失败返回可读错误。
pub async fn bind(port: u32) -> Result<TcpListener, String> {
    let addr = format!("127.0.0.1:{port}");
    TcpListener::bind(&addr)
        .await
        .map_err(|e| format!("无法监听 {addr}：{e}"))
}

/// 在 tokio runtime 上跑 accept 循环。handler 收到 (tool, body)。
/// 仅监听 127.0.0.1 本机回环，不做 token 校验。
pub fn spawn(listener: TcpListener, handler: EventHandler) -> tauri::async_runtime::JoinHandle<()> {
    tauri::async_runtime::spawn(async move {
        let clients = Arc::new(Semaphore::new(16));
        loop {
            match listener.accept().await {
                Ok((stream, _peer)) => {
                    let Ok(slot) = clients.clone().try_acquire_owned() else {
                        continue;
                    };
                    let handler = handler.clone();
                    tauri::async_runtime::spawn(async move {
                        let _slot = slot;
                        let _ = tokio::time::timeout(
                            Duration::from_secs(5),
                            handle_connection(stream, &handler),
                        )
                        .await;
                    });
                }
                Err(_) => {
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
            }
        }
    })
}

async fn handle_connection(mut stream: TcpStream, handler: &EventHandler) -> Result<(), ()> {
    let mut buf: Vec<u8> = Vec::new();
    let mut tmp = [0u8; 1024];
    let header_end;
    loop {
        let n = stream.read(&mut tmp).await.map_err(|_| ())?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = find_subsequence(&buf, b"\r\n\r\n") {
            header_end = pos + 4;
            if header_end > MAX_HEADER_BYTES {
                return respond(&mut stream, 431, "request header too large").await;
            }
            break;
        }
        if buf.len() > MAX_HEADER_BYTES {
            return respond(&mut stream, 431, "request header too large").await;
        }
    }

    let header_text = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = header_text.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split(' ');
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("");

    if path == "/health" && method == "GET" {
        return respond(&mut stream, 200, "{\"ok\":true}").await;
    }
    if method != "POST" {
        return respond(&mut stream, 405, "method not allowed").await;
    }
    let Some(tool) = path
        .strip_prefix("/hook/")
        .filter(|tool| crate::tool_hook_config::find_tool(tool).is_some())
    else {
        return respond(&mut stream, 404, "not found").await;
    };
    let mut length = None;
    let mut is_json = false;
    for line in lines.filter(|s| !s.is_empty()) {
        let Some((name, value)) = line.split_once(':') else {
            return respond(&mut stream, 400, "bad header").await;
        };
        match name.trim().to_ascii_lowercase().as_str() {
            "content-length" => {
                let Ok(n) = value.trim().parse::<usize>() else {
                    return respond(&mut stream, 400, "bad length").await;
                };
                if length.replace(n).is_some() {
                    return respond(&mut stream, 400, "duplicate length").await;
                }
            }
            "content-type" => {
                is_json = value
                    .split(';')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .eq_ignore_ascii_case("application/json")
            }
            // 仅处理本机插件的定长 JSON 请求，拒绝普通网页和分块传输。
            "origin" | "transfer-encoding" => {
                return respond(&mut stream, 400, "unsupported request").await
            }
            _ => {}
        }
    }
    let Some(size) = length.filter(|n| *n > 0) else {
        return respond(&mut stream, 400, "missing body").await;
    };
    if !is_json {
        return respond(&mut stream, 415, "expected JSON").await;
    }
    if size > MAX_BODY_BYTES {
        return respond(&mut stream, 413, "body too large").await;
    }
    let mut body = buf[header_end..].to_vec();
    let received = body.len().min(size);
    body.resize(size, 0);
    if stream.read_exact(&mut body[received..]).await.is_err() {
        return respond(&mut stream, 400, "incomplete body").await;
    }
    let Ok(body_str) = String::from_utf8(body) else {
        return respond(&mut stream, 400, "invalid UTF-8").await;
    };
    handler(tool.to_string(), body_str);
    respond(&mut stream, 200, "{\"ok\":true}").await
}

async fn respond(stream: &mut TcpStream, status: u16, body: &str) -> Result<(), ()> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        415 => "Unsupported Media Type",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        _ => "Error",
    };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(response.as_bytes())
        .await
        .map_err(|_| ())?;
    let _ = stream.shutdown().await;
    Ok(())
}

fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_header_terminator() {
        let buf = b"POST /hook/opencode HTTP/1.1\r\nHost: x\r\n\r\nbody";
        assert_eq!(find_subsequence(buf, b"\r\n\r\n"), Some(37));
        assert_eq!(find_subsequence(b"no terminator", b"\r\n\r\n"), None);
    }

    async fn post(headers: &str, body: &str) -> (u16, usize) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let listener = bind(0).await.unwrap();
        let mut stream = TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();
        let (server, _) = listener.accept().await.unwrap();
        let count = Arc::new(AtomicUsize::new(0));
        let called = count.clone();
        let handler: EventHandler = Arc::new(move |name, body| {
            assert_eq!(name, "codex");
            assert_eq!(body, "{}");
            called.fetch_add(1, Ordering::Relaxed);
        });
        let request = format!("POST /hook/codex HTTP/1.1\r\n{headers}\r\n\r\n{body}");
        stream.write_all(request.as_bytes()).await.unwrap();
        stream.shutdown().await.unwrap();
        handle_connection(server, &handler).await.unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).await.unwrap();
        (
            reply.split_whitespace().nth(1).unwrap().parse().unwrap(),
            count.load(Ordering::Relaxed),
        )
    }

    #[tokio::test]
    async fn accepts_only_complete_local_json_requests() {
        let headers = "Content-Type: application/json; charset=utf-8\r\nContent-Length: 2";
        assert_eq!(post(headers, "{}").await, (200, 1));
        assert_eq!(post(headers, "{").await, (400, 0));
        assert_eq!(post("Content-Length: 2", "{}").await, (415, 0));
        assert_eq!(
            post(&format!("{headers}\r\nOrigin: https://example.test"), "{}").await,
            (400, 0)
        );
        assert_eq!(
            post(&format!("{headers}\r\nContent-Length: 2"), "{}").await,
            (400, 0)
        );
        assert_eq!(
            post(
                "Content-Type: application/json\r\nContent-Length: 65537",
                ""
            )
            .await,
            (413, 0)
        );
    }
}
