//! 主对话、计划消息与复习共用的回复协议和角色表达。
use crate::db::{AppSettings, Message};
use crate::{llm, usage, ModelConfig};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Debug, Deserialize)]
pub struct BilingualReply {
    pub chinese_text: String,
    #[serde(default)]
    pub japanese_text: String,
    #[serde(default)]
    pub emotion: String,
    /// 需要反馈结果的复杂任务：委派给后台代理执行的任务描述。
    #[serde(default)]
    pub follow_up_task: Option<String>,
    /// 模型只能在允许范围中选择目标和题型，题目与答案由本地生成。
    #[serde(default)]
    pub quiz: Option<crate::study::QuizChoice>,
}

impl BilingualReply {
    /// 业务层另行校验可选的题目和委派，普通文本、表情、语音走相同的入库格式。
    pub fn message(&self, trigger_type: &str, session: &str) -> Message {
        Message {
            id: uuid::Uuid::new_v4().to_string(),
            role: "assistant".into(),
            content: self.chinese_text.trim().into(),
            japanese_text: (!self.japanese_text.trim().is_empty())
                .then(|| self.japanese_text.trim().into()),
            emotion: Some(normalize_emotion(&self.emotion)),
            trigger_type: trigger_type.into(),
            created_at: chrono::Utc::now().timestamp_millis(),
            session: session.into(),
            quiz: None,
        }
    }
}

fn day_period_label(hour: u32) -> &'static str {
    match hour {
        5..=7 => "清晨",
        8..=10 => "上午",
        11..=12 => "中午",
        13..=16 => "下午",
        17..=18 => "傍晚",
        19..=22 => "晚上",
        _ => "深夜",
    }
}

/// 带时段说明的本地时间描述，供系统提示词注入。
pub(crate) fn local_time_description() -> String {
    use chrono::Timelike;
    let now = chrono::Local::now();
    format!(
        "{}（{}）",
        now.format("%Y-%m-%d %H:%M:%S %:z"),
        day_period_label(now.hour())
    )
}

/// 当前消息保留原文。旧消息按近到远分配预算，避免单条长回复挤掉所有近期上下文。
pub fn history_to_json(history: Vec<Message>) -> Vec<Value> {
    let mut previous = Vec::new();
    let mut remaining = 6_000usize;
    for msg in history
        .into_iter()
        .rev()
        .filter(|m| matches!(m.role.as_str(), "user" | "assistant"))
    {
        if remaining == 0 {
            break;
        }
        // 历史中的助手消息只提供正文，避免模型照着旧的时间戳和双语格式续写。
        let current = previous.is_empty() && msg.role == "user";
        let ts = chrono::DateTime::from_timestamp_millis(msg.created_at)
            .filter(|_| msg.role == "user" && !current)
            .map(|t| {
                t.with_timezone(&chrono::Local)
                    .format("[%m-%d %H:%M] ")
                    .to_string()
            })
            .unwrap_or_default();
        let body = if current {
            msg.content
        } else {
            let limit = remaining.min(1200);
            let content = if msg.role == "assistant" && msg.session == "main" {
                channels(
                    &msg.content,
                    msg.japanese_text.as_deref().unwrap_or_default(),
                )
                .0
            } else {
                &msg.content
            };
            let mut text = content.chars().take(limit).collect::<String>();
            let used = text.chars().count();
            if text.len() != content.len() {
                text.push('…');
            }
            remaining -= used;
            text
        };
        previous.push(json!({"role":msg.role,"content":format!("{ts}{body}")}));
    }
    previous.reverse();
    previous
}

/// 只识别历史记录格式的行首时间标签，正文中的日期、约定时间和方括号保持原样。
fn without_timestamp(text: &str) -> &str {
    let text = text.trim();
    let Some((stamp, rest)) = text.strip_prefix('[').and_then(|s| s.split_once(']')) else {
        return text;
    };
    let timestamp = match stamp.len() {
        5 => chrono::NaiveTime::parse_from_str(stamp, "%H:%M").is_ok(),
        8 => chrono::NaiveTime::parse_from_str(stamp, "%T").is_ok(),
        11 | 14 | 16 | 19 => {
            let full = if stamp.len() <= 14 {
                format!("2000-{stamp}")
            } else {
                stamp.to_owned()
            };
            ["%Y-%m-%d %H:%M", "%Y-%m-%d %T"]
                .iter()
                .any(|format| chrono::NaiveDateTime::parse_from_str(&full, format).is_ok())
        }
        _ => false,
    };
    if timestamp {
        rest.trim_start()
    } else {
        text
    }
}

fn without_label<'a>(text: &'a str, labels: &[&str]) -> &'a str {
    labels
        .iter()
        .find_map(|label| {
            let rest = text.strip_prefix(label)?.trim_start();
            rest.strip_prefix(['：', ':']).map(str::trim_start)
        })
        .unwrap_or(text)
}

fn kana(text: &str) -> bool {
    text.chars()
        .any(|c| matches!(c, 'ぁ'..='ゖ' | 'ァ'..='ヺ' | 'ｦ'..='ﾝ'))
}

/// 部分兼容接口会忽略工具约束，直接给出「中文 + 换行 + 日文」。
/// 只拆分独立的朗读段，不按字符过滤中文句子里的日语词汇、例句或代码。
fn channels<'a>(text: &'a str, voice: &'a str) -> (&'a str, &'a str) {
    let zh = without_label(
        without_timestamp(text),
        &["中文", "中文回复", "chinese_text"],
    );
    let ja_labels = [
        "日语",
        "日文",
        "日语朗读",
        "日语译文",
        "日本語",
        "japanese_text",
    ];
    let ja = without_label(without_timestamp(voice), &ja_labels);
    if zh.contains("```") {
        return (zh, ja);
    }
    let mut offset = 0;
    for line in zh.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        let trimmed = without_timestamp(line);
        let labeled = without_label(trimmed, &ja_labels) != trimmed;
        if !labeled && !kana(trimmed) {
            continue;
        }
        let (left, right) = zh.split_at(start);
        let left = left.trim_end();
        let reading = without_label(without_timestamp(right), &ja_labels);
        let parallel = (ja.is_empty() || ja == reading)
            && !left.ends_with(['：', ':'])
            && left.chars().any(|c| matches!(c, '一'..='鿿'))
            && reading.lines().filter(|s| !s.trim().is_empty()).all(kana);
        if !left.is_empty() && !reading.is_empty() && (labeled || parallel) {
            return (left, if ja.is_empty() { reading } else { ja });
        }
        break;
    }
    (zh, ja)
}

pub fn reply_choice() -> Value {
    json!({"type":"function","function":{"name":"reply_to_user"}})
}

pub fn reply_tool(voice: bool, study: bool, delegate: bool) -> Value {
    let mut properties = json!({
        "chinese_text": {"type":"string","description":"只显示中文正文，不要时间戳、角色标签或附带朗读译文"},
        "emotion": {"type":"string","enum":["shy","affectionate","sad","happy","calm","angry","battle","self_deprecating"]}
    });
    let mut required = vec!["chinese_text", "emotion"];
    if voice {
        required.push("japanese_text");
        properties["japanese_text"] = json!({"type":"string","description":"只在此字段填写与中文含义相同的自然日文，供朗读，不带标签、时间戳"});
    }
    if delegate {
        properties["follow_up_task"] = json!({
            "type":"string","maxLength":2000,
            "description":"仅在用户明确要求调用外部工具时填写任务描述，后台完成后会另行反馈"
        });
    }
    if study {
        properties["quiz"] = json!({
            "type":"object","description":"选一个本轮可练习的词，系统会生成题干和三个选项",
            "properties":{
                "quiz_type":{"type":"string","enum":["meaning","spelling","reading"]},
                "word_id":{"type":"integer","description":"候选清单中的目标词编号"}
            },
            "required":["quiz_type","word_id"],
            "additionalProperties":false
        });
    }
    json!({
        "type":"function",
        "function":{
            "name":"reply_to_user",
            "description":"用本工具给出最终回复。",
            "parameters":{"type":"object","properties":properties,"required":required,"additionalProperties":false}
        }
    })
}

pub fn parse_reply(message: &Value, require_voice: bool) -> Result<BilingualReply, String> {
    let function = message["tool_calls"]
        .as_array()
        .and_then(|calls| {
            calls
                .iter()
                .map(|call| &call["function"])
                .find(|f| f["name"] == "reply_to_user")
        })
        .or_else(|| {
            (message["function_call"]["name"] == "reply_to_user")
                .then_some(&message["function_call"])
        });
    let data = if let Some(function) = function {
        llm::arguments(&function["arguments"])?
    } else {
        let text = llm::text(message)?;
        // 普通口语或包含代码片段的回答也能直接显示。只有明显的结构化回复才走字段校验。
        let structured = text.starts_with('{')
            || text.contains("\"chinese_text\"")
            || text.starts_with("```json");
        if !structured {
            json!({"chinese_text":text,"emotion":"calm"})
        } else {
            llm::json_object(text)?
        }
    };
    let mut reply: BilingualReply =
        serde_json::from_value(data).map_err(|_| "回复字段不完整或格式无效")?;
    let (zh, ja) = channels(&reply.chinese_text, &reply.japanese_text);
    (reply.chinese_text, reply.japanese_text) = (zh.to_owned(), ja.to_owned());
    if reply.chinese_text.is_empty() {
        return Err("回复内容不能为空".into());
    }
    if require_voice && reply.japanese_text.is_empty() {
        return Err("语音开启时必须提供 japanese_text 朗读稿".into());
    }
    Ok(reply)
}

/// 非交互场景只允许生成回复，不暴露任何可执行动作。仅对输出格式修正一次。
pub async fn request_reply(
    model: &ModelConfig,
    base_messages: &[Value],
    temperature: f32,
    quiz: bool,
    voice: bool,
) -> Result<BilingualReply, String> {
    let mut messages = base_messages.to_vec();
    for attempt in 0..2 {
        let message = llm::complete(
            model,
            json!({
                "model":model.model, "messages":messages,
                "tools":[reply_tool(voice,quiz,false)],
                "tool_choice":reply_choice(),
                "temperature":temperature,"thinking":{"type":"disabled"}
            }),
            usage::CAT_CHAT,
        )
        .await?;
        match parse_reply(&message,voice) {
            Ok(reply)=>return Ok(reply),
            Err(error) if attempt==0=>messages.push(json!({"role":"system","content":format!("请修正回复格式并调用 reply_to_user。{error}")})),
            Err(error)=>return Err(error),
        }
    }
    Err("回复生成失败".into())
}

pub(crate) fn normalize_emotion(value: &str) -> String {
    match value.trim().to_lowercase().as_str() {
        "shy" | "害羞" => "shy",
        "affectionate" | "撒娇" | "sweet" => "affectionate",
        "sad" | "委屈" | "hurt" => "sad",
        "relieved" | "欣慰" | "happy" | "高兴" => "happy",
        "lazy" | "慵懒" | "calm" | "平静" => "calm",
        "reproachful" | "责备" | "angry" | "生气" => "angry",
        "battle" | "战斗" | "excited" => "battle",
        "self_deprecating" | "自嘲" => "self_deprecating",
        _ => "calm",
    }
    .to_string()
}

/// 主循环读写的会话标识：学习模式 + 隔离开启时走独立学习会话，否则归入主会话。
pub(crate) fn study_session(settings: &AppSettings) -> &'static str {
    if settings.study_enabled && settings.study_isolated {
        "study"
    } else {
        "main"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalizes_model_emotions_for_voice_routing() {
        assert_eq!(normalize_emotion("高兴"), "happy");
        assert_eq!(normalize_emotion("sad"), "sad");
        assert_eq!(normalize_emotion("unknown"), "calm");
    }

    #[test]
    fn accepts_plain_code_and_missing_optional_emotion_but_never_empty_answers() {
        for answer in ["早上好", "闭包写成 || { 42 }"] {
            let reply = parse_reply(&json!({"content":answer}), false).unwrap();
            assert_eq!(reply.chinese_text, answer);
        }
        let reply = parse_reply(&json!({"content":"{\"chinese_text\":\"早安\"}"}), false).unwrap();
        assert_eq!(normalize_emotion(&reply.emotion), "calm");
        assert!(parse_reply(&json!({"content":"{\"chinese_text\":\"\"}"}), false).is_err());
        assert!(parse_reply(&json!({"content":"早安"}), true).is_err());
    }
    #[test]
    fn separates_display_and_speech_without_removing_real_times_or_study_material() {
        for content in [
            "[12-26 16:32] 现在是 16:32。\r\n\r\n今は午後四時半です。",
            "现在是 16:32。\n今は午後四時半です。",
            "中文：现在是 16:32。\n日语：今は午後四時半です。",
            "[16:32] 现在是 16:32。\n[16:32] 今は午後四時半です。",
        ] {
            let reply = parse_reply(&json!({"content":content}), true).unwrap();
            let msg = reply.message("user_voice", "main");
            assert_eq!(msg.content, "现在是 16:32。");
            assert_eq!(msg.japanese_text.as_deref(), Some("今は午後四時半です。"));
        }
        for text in [
            "[日程] 明天 12:00 出门。",
            "「あさ」是早晨。\n例句：朝です。",
            "例句：\nおやすみ。",
            "代码示例\n```\nこんにちは\n```",
        ] {
            assert_eq!(channels(text, ""), (text, ""));
        }
        let msg = parse_reply(&json!({"tool_calls":[{"function":{
            "name":"reply_to_user","arguments":{"chinese_text":"[12-26 16:32] 你好。\nこんにちは。","japanese_text":"[12-26 16:32] こんにちは。"}
        }}]}), true).unwrap().message("user_text","main");
        assert_eq!(msg.content, "你好。");
        assert_eq!(msg.japanese_text.as_deref(), Some("こんにちは。"));
        let old = Message {
            content: "[12-26 16:32] 你好。\n\nこんにちは。".into(),
            japanese_text: None,
            ..msg
        };
        assert_eq!(history_to_json(vec![old])[0]["content"], "你好。");
    }

    #[test]
    fn history_budget_does_not_truncate_the_current_request() {
        let rows = (0..25)
            .map(|i| Message {
                id: i.to_string(),
                role: if i % 2 == 0 { "user" } else { "assistant" }.into(),
                content: "句".repeat(3000),
                japanese_text: None,
                emotion: None,
                trigger_type: "user_text".into(),
                created_at: i,
                session: "main".into(),
                quiz: None,
            })
            .collect();
        let context = history_to_json(rows);
        assert_eq!(context.len(), 6);
        assert_eq!(
            context[5]["content"]
                .as_str()
                .unwrap()
                .matches('句')
                .count(),
            3000
        );
        assert!(context[0]["content"].as_str().unwrap().ends_with('…'));
    }
}
