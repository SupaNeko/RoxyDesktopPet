//! 仅解读标准输出中的通知。无论输入多长，每个进程最多暂存一行、一个进度和一个结果。
use serde::Deserialize;
use std::time::{Duration, Instant};

const MAX_LINE: usize = 8 * 1024;
const MAX_MESSAGE: usize = 200;
const PROGRESS_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Frame {
    Progress { message: String },
    Result { message: String },
}

#[derive(Default)]
pub(super) struct Output {
    line: Vec<u8>,
    discarding: bool,
    next_progress: Option<Instant>,
    pending: Option<String>,
    result: Option<String>,
}

impl Output {
    /// UTF-8 和 CRLF 都可能被拆到两个读缓冲区里；超过上限的行连同后半段一起跳过。
    pub fn push(&mut self, bytes: &[u8]) {
        for part in bytes.split_inclusive(|b| *b == b'\n') {
            let newline = part.ends_with(b"\n");
            let body = if newline {
                &part[..part.len() - 1]
            } else {
                part
            };
            if !self.discarding {
                // 允许行尾多一个 CR，不计入正文长度。
                if self.line.len() + body.len() > MAX_LINE + 1 {
                    self.discarding = true;
                } else {
                    self.line.extend_from_slice(body);
                }
            }
            if newline {
                self.end_line();
            }
        }
    }

    fn end_line(&mut self) {
        if !self.discarding {
            let line = self.line.strip_suffix(b"\r").unwrap_or(&self.line);
            if let Some(frame) = parse(line) {
                let (slot, value) = match frame {
                    Frame::Progress { message } => (&mut self.pending, message),
                    Frame::Result { message } => (&mut self.result, message),
                };
                if let Some(message) = clean(&value) {
                    *slot = Some(message);
                }
            }
        }
        self.discarding = false;
        self.line.clear();
    }

    /// 高频更新只保留最新值，安静期间也由进程监视器定时取出最后一次进度。
    pub fn progress(&mut self, now: Instant) -> Option<String> {
        if self.next_progress.is_some_and(|next| now < next) {
            return None;
        }
        let progress = self.pending.take()?;
        self.next_progress = Some(now + PROGRESS_INTERVAL);
        Some(progress)
    }

    pub fn finish(mut self) -> Option<String> {
        self.end_line();
        self.result
    }
}

fn parse(line: &[u8]) -> Option<Frame> {
    if line.len() > MAX_LINE {
        return None;
    }
    // 对整行做严格解码，包括不会反序列化的未知字段。
    let text = std::str::from_utf8(line.strip_prefix(b"ROXY ")?).ok()?;
    serde_json::from_str(text).ok()
}

fn clean(message: &str) -> Option<String> {
    let text: String = message
        .trim()
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
                ' '
            } else {
                c
            }
        })
        .take(MAX_MESSAGE)
        .collect();
    (!text.trim().is_empty()).then(|| text.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_split_at_every_byte_keeps_only_valid_notifications() {
        let input = concat!(
            "普通日志\n ROXY {\"type\":\"result\",\"message\":\"不应接受\"}\n",
            "ROXY {\"type\":\"progress\",\"message\":\" 等待🦉 \",\"extra\":2}\r\n",
            "ROXY {\"type\":\"result\",\"message\":\"第一条\"}\n",
            "ROXY {\"type\":\"result\",\"message\":\"最后一条\"}\r\n",
            "ROXY {\"type\":\"result\",\"message\":\" \\n \"}\n",
            "ROXY {\"type\":\"unknown\",\"message\":\"无效\"}\n",
            "ROXY {\"type\":\"result\",\"message\":1}\n",
            "ROXY {\"type\":\"result\",\"message\":\"错误\"} extra\n"
        );
        let mut output = Output::default();
        for byte in input.bytes() {
            output.push(&[byte]);
        }
        output.push(b"ROXY {\"type\":\"result\",\"message\":\"bad\",\"ignored\":\"\xff\"}\n");
        assert_eq!(output.progress(Instant::now()).as_deref(), Some("等待🦉"));
        assert_eq!(output.finish().as_deref(), Some("最后一条"));
    }

    #[test]
    fn limits_bytes_before_decoding_and_never_resumes_mid_line() {
        let record = r#"ROXY {"type":"result","message":"合格"}"#;
        let mut output = Output::default();
        output.push(format!("{record}{}\r\n", " ".repeat(MAX_LINE - record.len())).as_bytes());
        output.push(
            format!("{record}{}\n", " ".repeat(MAX_LINE + 1 - record.len()))
                .replace("合格", "越界")
                .as_bytes(),
        );
        for _ in 0..128 {
            output.push(&[b'a'; MAX_LINE]);
        }
        assert!(output.line.len() <= MAX_LINE + 1);
        output.push(b"ROXY {\"type\":\"result\",\"message\":\"bad\"}\n");
        assert_eq!(output.finish().as_deref(), Some("合格"));
        let mut latest = Output::default();
        latest.push(
            format!(
                r#"ROXY {{"type":"result","message":"{}"}}"#,
                "猫".repeat(201)
            )
            .as_bytes(),
        );
        assert_eq!(latest.finish().unwrap().chars().count(), MAX_MESSAGE);
    }

    #[test]
    fn coalesces_progress_and_result_does_not_execute_markup() {
        let mut output = Output::default();
        let now = Instant::now();
        output.push(b"ROXY {\"type\":\"progress\",\"message\":\"1\"}\n");
        assert_eq!(output.progress(now).as_deref(), Some("1"));
        for i in 2..=100 {
            output.push(format!("ROXY {{\"type\":\"progress\",\"message\":\"{i}\"}}\n").as_bytes());
            assert!(output.progress(now + Duration::from_millis(i)).is_none());
        }
        assert_eq!(
            output.progress(now + PROGRESS_INTERVAL).as_deref(),
            Some("100")
        );
        assert!(output.progress(now + PROGRESS_INTERVAL * 2).is_none());
        output.push(b"ROXY {\"type\":\"result\",\"message\":\"<b>ok</b>\\n!\"}");
        assert_eq!(output.finish().as_deref(), Some("<b>ok</b> !"));
    }
}
