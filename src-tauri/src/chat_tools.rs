//! 主会话的本地工具。每轮只开放本次有权使用的工具；耗时的联网和 MCP 任务由后台代理接手。
use crate::db::{self, AppSettings, DbState, Message, Todo};
use crate::intent::{system_kinds, Intent};
use crate::reply::{self, BilingualReply};
use crate::{llm, memory, usage, ModelConfig};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

const MAX_ROUNDS: usize = 4;
const MAX_CALLS: usize = 6;

pub struct Turn<'a> {
    pub db: &'a DbState,
    pub user: &'a Message,
    pub settings: &'a AppSettings,
    pub intent: Intent,
    pub delegate: bool,
    pub quiz: bool,
}

#[derive(Default)]
pub struct Effects {
    pub created: Vec<Todo>,
    pub deleted: Vec<String>,
    listed: HashSet<String>,
    results: HashMap<String, String>,
}

fn schema(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({"type":"function","function":{"name":name,"description":description,
        "parameters":{"type":"object","properties":properties,"required":required,"additionalProperties":false}}})
}

impl Turn<'_> {
    fn tools(&self) -> Vec<Value> {
        let voice = self.settings.voice_output_mode == "gpt_sovits";
        let mut tools = vec![reply::reply_tool(voice, self.quiz, self.delegate)];
        if self.user.session != "main" {
            return tools;
        }
        if self.intent.recall {
            tools.push(schema(
                 "read_memory",
                 "需要补充旧事实时翻阅一篇记忆。依次为基本信息、喜好、习惯、计划、共同经历。",
                 json!({
                     "document":{"type":"string","enum":crate::memory_store::DOCUMENTS.map(|(id,_)|id)},
                     "keyword":{"type":"string","description":"可选的原文字词，不确定时留空"}
                 }),
                 &["document"],
            ));
        }
        if self.intent.create {
            let mut fields = json!({
                "title":{"type":"string","minLength":1,"maxLength":200},
                "due_at":{"type":"string","description":"未来的 RFC3339 时间，必须含时区"}
            });
            if self.intent.repeat {
                fields["repeat_every_minutes"] = json!({
                    "type":"integer","minimum":1,"maximum":525600,
                    "description":"仅当用户明确要求循环时填写"
                });
            }
            tools.push(schema(
                "create_todo",
                "按用户要求创建提醒。时间不明先询问。",
                fields,
                &["title", "due_at"],
            ));
        }
        if self.intent.list {
            tools.push(schema(
                "list_todos",
                "查看未完成待办及其 id。删除前必须先查。",
                json!({}),
                &[],
            ));
        }
        if self.intent.cancel {
            tools.push(schema(
                "delete_todo",
                "仅删除本轮已列出、用户明确要求取消且能唯一确认的待办。",
                json!({"todo_id":{"type":"string"}}),
                &["todo_id"],
            ));
        }
        let kinds = system_kinds(self.settings, &self.user.content);
        if !kinds.is_empty() {
            tools.push(schema(
                "read_system",
                "仅为回答用户关于当前电脑状态的提问读取对应一项。不用于寻找话题。",
                json!({
                    "kind":{"type":"string","enum":kinds}
                }),
                &["kind"],
            ));
        }
        tools
    }

    async fn execute(
        &self,
        name: &str,
        args: &Value,
        effects: &mut Effects,
    ) -> Result<String, String> {
        if self.user.session != "main" {
            return Err("学习会话未开放此工具".into());
        }
        let field = |key: &str| {
            args[key]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| format!("缺少字段 {key}"))
        };
        match name {
            "read_memory" if self.intent.recall => {
                let conn = self.db.0.lock().await;
                memory::read_section(
                    &conn,
                    field("document")?,
                    args["keyword"].as_str().unwrap_or_default(),
                )
            }
            "list_todos" if self.intent.list => {
                let conn = self.db.0.lock().await;
                let mut todos = db::list_pending_todos(&conn).map_err(|e| e.to_string())?;
                todos.truncate(100);
                effects.listed = todos.iter().map(|t| t.id.clone()).collect();
                let rows: Vec<_> = todos
                    .iter()
                    .map(|t| {
                        let due = chrono::DateTime::from_timestamp_millis(t.due_at_utc)
                            .map(|value| value.with_timezone(&chrono::Local).to_rfc3339());
                        json!({
                            "id":t.id,"title":t.title,"due_at":due,
                            "repeat_every_minutes":t.repeat_interval_minutes
                        })
                    })
                    .collect();
                Ok(json!({"范围":"最近的 100 项以内","待办":rows}).to_string())
            }
            "create_todo" if self.intent.create => {
                let title = field("title")?;
                if title.chars().count() > 200 {
                    return Err("提醒内容过长".into());
                }
                let date = chrono::DateTime::parse_from_rfc3339(field("due_at")?)
                    .map_err(|_| "提醒时间格式无效")?;
                let due = date.timestamp_millis();
                let timezone = date.offset().to_string();
                if due <= chrono::Utc::now().timestamp_millis() {
                    return Err("提醒时间必须晚于当前时间".into());
                }
                let repeat = match args.get("repeat_every_minutes") {
                    None | Some(Value::Null) => None,
                    Some(_) if !self.intent.repeat => return Err("用户没有明确要求循环提醒".into()),
                    Some(value) => Some(
                        value
                            .as_i64()
                            .filter(|v| (1..=525_600).contains(v))
                            .ok_or("循环间隔必须为 1 到 525600 的整数分钟")?,
                    ),
                };
                if let Some(todo) = effects.created.iter().find(|t| {
                    t.title == title && t.due_at_utc == due && t.repeat_interval_minutes == repeat
                }) {
                    return serde_json::to_string(todo).map_err(|_| "无法读取已建立的待办".into());
                }
                let mut conn = self.db.0.lock().await;
                let todo = db::create_todo(
                    &mut conn,
                    title,
                    due,
                    &timezone,
                    Some(&self.user.id),
                    repeat,
                )
                .map_err(|e| e.to_string())?;
                let result = serde_json::to_string(&todo).map_err(|_| "无法读取已建立的待办")?;
                effects.created.push(todo);
                Ok(result)
            }
            "delete_todo" if self.intent.cancel => {
                let id = field("todo_id")?;
                if !effects.listed.remove(id) {
                    return Err("请先列出当前待办并确认 id".into());
                }
                let mut conn = self.db.0.lock().await;
                if !db::delete_todo(&mut conn, id).map_err(|e| e.to_string())? {
                    return Err("该待办已不存在".into());
                }
                effects.deleted.push(id.to_string());
                Ok("已删除".into())
            }
            "read_system" => {
                let kind = field("kind")?;
                let mut current = {
                    let conn = self.db.0.lock().await;
                    db::get_settings(&conn).map_err(|e| e.to_string())?
                };
                if !system_kinds(&current, &self.user.content).contains(&kind)
                    || !system_kinds(self.settings, &self.user.content).contains(&kind)
                {
                    return Err("本次没有对应授权或提问".into());
                }
                current.system_status_enabled = kind == "hardware";
                current.taskbar_apps_enabled = kind == "apps";
                current.now_playing_enabled = kind == "media";
                let summary = tokio::time::timeout(
                    Duration::from_secs(3),
                    crate::system_monitor::context_summary(&current),
                )
                .await
                .map_err(|_| "读取系统状态超时")?;
                Ok(summary.chars().take(1600).collect())
            }
            _ => Err("本轮未开放该工具".into()),
        }
    }

    /// 先让模型在回复和实际工具之间选择。只有读取/操作或格式需要纠正时才追加请求。
    pub async fn respond(
        &self,
        model: &ModelConfig,
        mut messages: Vec<Value>,
        effects: &mut Effects,
    ) -> Result<BilingualReply, String> {
        let tools = self.tools();
        let voice = self.settings.voice_output_mode == "gpt_sovits";
        let mut call_count = 0;
        let mut corrected = false;
        let mut format_retry = false;
        let mut fallback = None;
        for round in 0..MAX_ROUNDS {
            let finishing = format_retry || round == MAX_ROUNDS - 1 || call_count >= MAX_CALLS;
            let offered = if finishing { &tools[..1] } else { &tools[..] };
            // 只有回复工具时直接约束双语字段，保留其他轮次按需选择工具的能力。
            let choice = if voice && offered.len() == 1 {
                reply::reply_choice()
            } else {
                json!("auto")
            };
            let result = llm::complete(
                model,
                json!({
                    "model":model.model,"messages":messages,"tools":offered,"tool_choice":choice,
                    "temperature":0.7,"thinking":{"type":"disabled"}
                }),
                usage::CAT_CHAT,
            )
            .await;
            let answer = match result {
                Ok(answer) => answer,
                Err(error) => return fallback.ok_or(error),
            };
            let calls = answer["tool_calls"].as_array().cloned().unwrap_or_default();
            if calls.is_empty()
                || calls
                    .iter()
                    .all(|c| c["function"]["name"] == "reply_to_user")
            {
                match reply::parse_reply(&answer, voice && !corrected && !finishing) {
                    Ok(mut response) => {
                        if let Some(reason) =
                            effects.unconfirmed(self.intent, &response.chinese_text)
                        {
                            if !corrected && !finishing {
                                corrected = true;
                                messages.push(json!({"role":"system","content": format!("{reason}。请先执行对应工具，条件不明先询问，不要承诺未完成的操作。")}));
                                continue;
                            }
                            response.chinese_text = format!("{reason}，请核对待办列表。");
                            response.japanese_text.clear();
                            response.emotion = "calm".into();
                            response.quiz = None;
                            response.follow_up_task = None;
                        }
                        if !self.delegate {
                            response.follow_up_task = None;
                        }
                        if !self.quiz {
                            response.quiz = None;
                        }
                        return Ok(response);
                    }
                    Err(error) if !corrected && !finishing => {
                        corrected = true;
                        // 格式修正只允许重新给出回复，不能借机再次执行本地写操作。
                        format_retry = true;
                        fallback = reply::parse_reply(&answer, false).ok().filter(|r| {
                            r.follow_up_task.is_none()
                                && r.quiz.is_none()
                                && effects.unconfirmed(self.intent, &r.chinese_text).is_none()
                        });
                        messages.push(json!({"role":"system","content":format!("{error}。请按 reply_to_user 要求分别填写所有必填字段，不要把译文写进中文正文。")}));
                        continue;
                    }
                    Err(error) => return fallback.ok_or(error),
                }
            }
            if finishing || calls.len() + call_count > MAX_CALLS {
                return Err("本轮工具调用次数已达上限".into());
            }
            call_count += calls.len();
            messages.push(answer);
            for call in calls {
                let id = call["id"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or("工具调用缺少 id")?;
                let result = match llm::tool_call(&call) {
                    Ok((_, "reply_to_user", _)) => {
                        "请先查看同轮的工具执行结果，再单独回复。".into()
                    }
                    Ok((_, name, args))
                        if offered.iter().any(|v| v["function"]["name"] == name) =>
                    {
                        let key = format!("{name}:{args}");
                        if let Some(result) = effects.results.get(&key) {
                            result.clone()
                        } else {
                            match self.execute(name, &args, effects).await {
                                Ok(result) => {
                                    if matches!(
                                        name,
                                        "create_todo"
                                            | "delete_todo"
                                            | "read_system"
                                            | "read_memory"
                                    ) {
                                        effects.results.insert(key, result.clone());
                                    }
                                    result
                                }
                                Err(error) => format!("操作失败：{error}"),
                            }
                        }
                    }
                    Ok(_) => "本次未提供该工具，不得声称已执行。".into(),
                    Err(error) => format!("无效工具参数：{error}"),
                };
                messages.push(json!({"role":"tool","tool_call_id":id,"content":result}));
            }
        }
        Err("工具执行未获得最终回复".into())
    }
}

impl Effects {
    /// 没有本地写入凭证时，常见的成功承诺不能直接交给用户。追问和失败说明正常通过。
    fn unconfirmed(&self, intent: Intent, text: &str) -> Option<&'static str> {
        let contains = |words: &str| words.split_ascii_whitespace().any(|w| text.contains(w));
        if contains("？ ? 无法 失败 不能 没有 未能 没能 还没 没找到 不确定 不成功 做不到")
        {
            return None;
        }
        if intent.create && self.created.is_empty()
            && contains("提醒你 提醒您 会叫你 会喊你 到时叫 已记下 记下了 设好了 设置好 已设置 安排好 已安排 已创建 加好了 已添加 已为你设"){
            return Some("这条提醒还没有创建");
        }
        if intent.cancel && self.deleted.is_empty()
            && contains("已取消 取消了 取消好 已删除 删掉了 删好了 删除了 已移除 移除了 已关闭 不会再提醒 不再提醒"){
            return Some("这条提醒还没有取消");
        }
        None
    }

    /// 写操作已落库后模型超时，也要准确告知用户已经发生的动作，避免再次执行。
    pub fn receipt(&self) -> Option<BilingualReply> {
        let mut lines = Vec::new();
        if !self.created.is_empty() {
            lines.push(format!("已创建 {} 条提醒", self.created.len()));
        }
        if !self.deleted.is_empty() {
            lines.push(format!("已取消 {} 条提醒", self.deleted.len()));
        }
        (!lines.is_empty()).then(|| BilingualReply {
            chinese_text: format!("{}。其余结果暂时没能确认。", lines.join("，")),
            japanese_text: String::new(),
            emotion: "calm".into(),
            quiz: None,
            follow_up_task: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::fixture::mock;

    fn input(content: &str) -> Message {
        Message {
            id: "u".into(),
            session: "main".into(),
            role: "user".into(),
            content: content.into(),
            created_at: 0,
            japanese_text: None,
            emotion: None,
            quiz: None,
            trigger_type: "user_text".into(),
        }
    }

    fn state() -> DbState {
        DbState(tokio::sync::Mutex::new(
            db::open(std::path::Path::new(":memory:")).unwrap(),
        ))
    }

    fn turn<'a>(db: &'a DbState, settings: &'a AppSettings, user: &'a Message) -> Turn<'a> {
        Turn {
            db,
            settings,
            user,
            intent: Intent::for_turn(user, &[]),
            delegate: false,
            quiz: false,
        }
    }

    fn call(id: &str, name: &str, args: Value) -> Value {
        json!({"role":"assistant","tool_calls":[{"id":id,"type":"function","function":{"name":name,"arguments":args.to_string()}}]})
    }

    fn reply() -> Value {
        call(
            "reply",
            "reply_to_user",
            json!({"chinese_text":"好啊。","emotion":"happy"}),
        )
    }

    #[tokio::test]
    async fn ordinary_chat_is_one_request_without_voice_or_expensive_tools() {
        let (model, server) = mock(vec![reply()]).await;
        let db = state();
        let settings = AppSettings {
            system_status_enabled: true,
            taskbar_apps_enabled: true,
            now_playing_enabled: true,
            ..Default::default()
        };
        let user = input("今天好开心！");
        let mut effects = Effects::default();
        let answer = turn(&db, &settings, &user)
            .respond(&model, vec![], &mut effects)
            .await
            .unwrap();
        assert_eq!(answer.chinese_text, "好啊。");
        assert!(answer.japanese_text.is_empty());
        let requests = server.await.unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0]["tools"].as_array().unwrap().len(), 1);
        let body = requests[0].to_string();
        for absent in [
            "japanese_text",
            "read_system",
            "create_todo",
            "follow_up_task",
            "quiz",
        ] {
            assert!(!body.contains(absent));
        }
    }

    #[tokio::test]
    async fn missing_reading_corrects_only_the_reply_without_reopening_other_tools() {
        let (model, server) = mock(vec![
            reply(),
            call(
                "r2",
                "reply_to_user",
                json!({"chinese_text":"好啊。","japanese_text":"いいですよ。","emotion":"happy"}),
            ),
        ])
        .await;
        let db = state();
        let settings = AppSettings {
            voice_output_mode: "gpt_sovits".into(),
            ..Default::default()
        };
        let user = input("你还记得我的计划吗？");
        let response = turn(&db, &settings, &user)
            .respond(&model, vec![], &mut Effects::default())
            .await
            .unwrap();
        assert_eq!(response.japanese_text, "いいですよ。");
        let calls = server.await.unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0]["tool_choice"], "auto");
        assert_eq!(calls[1]["tools"].as_array().unwrap().len(), 1);
        assert_eq!(calls[1]["tool_choice"]["function"]["name"], "reply_to_user");
    }

    #[tokio::test]
    async fn actual_tool_result_is_returned_to_model_before_reply() {
        let (model, server) = mock(vec![
            call("tools", "read_memory", json!({"document":"plans"})),
            reply(),
        ])
        .await;
        let db = state();
        let settings = AppSettings::default();
        let user = input("你还记得我的计划吗？");
        turn(&db, &settings, &user)
            .respond(&model, vec![], &mut Effects::default())
            .await
            .unwrap();
        let requests = server.await.unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(
            requests[1]["messages"][1],
            json!({"role":"tool","tool_call_id":"tools","content":"没有相关记录"})
        );
    }

    #[tokio::test]
    async fn write_retries_are_idempotent_and_delete_requires_list_first() {
        let db = state();
        let settings = AppSettings::default();
        let user = input("明天提醒我喝水");
        let due = (chrono::Utc::now() + chrono::Duration::days(1)).to_rfc3339();
        let create = json!({"title":"喝水","due_at":due});
        let (model, server) = mock(vec![
            call("1", "create_todo", create.clone()),
            call("2", "create_todo", create),
            reply(),
        ])
        .await;
        let mut effects = Effects::default();
        let session = turn(&db, &settings, &user);
        session.respond(&model, vec![], &mut effects).await.unwrap();
        assert_eq!(server.await.unwrap().len(), 3);
        assert_eq!(effects.created.len(), 1);
        let id = effects.created[0].id.clone();
        let delete = json!({"todo_id":id});
        let invalid = json!({"title":"喝水","due_at":due,"repeat_every_minutes":-2});
        assert!(session
            .execute("create_todo", &invalid, &mut effects)
            .await
            .is_err());
        assert!(session
            .execute("list_todos", &json!({}), &mut effects)
            .await
            .is_err());
        assert!(session
            .execute("delete_todo", &delete, &mut effects)
            .await
            .is_err());
        let cancel = input("取消喝水的提醒");
        let session = turn(&db, &settings, &cancel);
        let mut effects = Effects::default();
        assert!(session
            .execute("delete_todo", &delete, &mut effects)
            .await
            .is_err());
        assert!(session
            .execute("list_todos", &json!({}), &mut effects)
            .await
            .unwrap()
            .contains(&id));
        session
            .execute("delete_todo", &delete, &mut effects)
            .await
            .unwrap();
        assert!(effects.receipt().unwrap().chinese_text.contains("已取消"));
        assert!(session
            .execute("delete_todo", &delete, &mut effects)
            .await
            .is_err());
    }

    #[tokio::test]
    async fn authorization_and_isolated_sessions_restrict_tools() {
        let db = state();
        let settings = AppSettings::default();
        let user = input("我正在听什么歌，CPU 占用多少？");
        assert!(system_kinds(&settings, &user.content).is_empty());
        let allowed = AppSettings {
            now_playing_enabled: true,
            ..Default::default()
        };
        assert_eq!(system_kinds(&allowed, &user.content), vec!["media"]);
        let session = turn(&db, &allowed, &user);
        // 页面已撤销权限，旧会话快照不得继续读取。
        assert!(session
            .execute(
                "read_system",
                &json!({"kind":"media"}),
                &mut Effects::default()
            )
            .await
            .is_err());
        let isolated = Message {
            session: "study".into(),
            ..input("删除待办并告诉我正在听什么歌")
        };
        assert_eq!(turn(&db, &allowed, &isolated).tools().len(), 1);
    }

    #[tokio::test]
    async fn malformed_tool_choice_cannot_read_apps_in_casual_chat() {
        let (model, server) = mock(vec![
            call("1", "read_system", json!({"kind":"apps"})),
            reply(),
        ])
        .await;
        let db = state();
        let settings = AppSettings {
            taskbar_apps_enabled: true,
            ..Default::default()
        };
        let user = input("我今天写程序有点累");
        let session = turn(&db, &settings, &user);
        session
            .respond(&model, vec![], &mut Effects::default())
            .await
            .unwrap();
        let requests = server.await.unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0]["tools"].as_array().unwrap().len(), 1);
        assert!(requests[1]["messages"][1]["content"]
            .as_str()
            .unwrap()
            .contains("未提供"));
    }

    #[tokio::test]
    async fn plain_chat_ignores_unoffered_background_tasks_and_quizzes() {
        let choice = call(
            "1",
            "reply_to_user",
            json!({
                "chinese_text":"早上好","emotion":"calm","follow_up_task":"无关任务",
                "quiz":{"quiz_type":"meaning","word_id":1,"options":["一","二","三"],"correct_index":0,"question":"选哪个"}
            }),
        );
        let (model, server) = mock(vec![choice]).await;
        let db = state();
        let settings = AppSettings::default();
        let user = input("早上好");
        let result = turn(&db, &settings, &user)
            .respond(&model, vec![], &mut Effects::default())
            .await
            .unwrap();
        assert!(result.quiz.is_none() && result.follow_up_task.is_none());
        assert_eq!(server.await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn unconfirmed_promise_is_corrected_once_without_inventing_a_reminder() {
        let db = state();
        let settings = AppSettings::default();
        let user = input("明天八点提醒我上课");
        let session = turn(&db, &settings, &user);
        let promise = call(
            "fake",
            "reply_to_user",
            json!({"chinese_text":"设置好了，明天八点提醒你。"}),
        );
        let (model, server) = mock(vec![promise.clone(), promise]).await;
        let mut effects = Effects::default();
        let reply = session.respond(&model, vec![], &mut effects).await.unwrap();
        assert_eq!(server.await.unwrap().len(), 2);
        assert!(reply.chinese_text.contains("还没有创建"));
        assert!(effects.created.is_empty());
        assert!(effects
            .unconfirmed(session.intent, "我应该在几点提醒你？")
            .is_none());
        assert!(effects
            .unconfirmed(session.intent, "暂时无法设置好这个提醒。")
            .is_none());
    }

    #[tokio::test]
    async fn one_off_requests_cannot_create_recurring_todos_even_with_valid_period() {
        let db = state();
        let settings = AppSettings::default();
        let user = input("明天八点提醒我上课");
        let once = turn(&db, &settings, &user);
        assert!(!json!(once.tools())
            .to_string()
            .contains("repeat_every_minutes"));
        let due = (chrono::Utc::now() + chrono::Duration::days(1)).to_rfc3339();
        let args = json!({"title":"上课","due_at":due,"repeat_every_minutes":1440});
        let mut effects = Effects::default();
        assert!(once
            .execute("create_todo", &args, &mut effects)
            .await
            .is_err());
        let daily = input("每天八点提醒我上课");
        let repeat = turn(&db, &settings, &daily);
        assert!(json!(repeat.tools())
            .to_string()
            .contains("repeat_every_minutes"));
        repeat
            .execute("create_todo", &args, &mut effects)
            .await
            .unwrap();
        assert_eq!(effects.created.len(), 1);
        assert_eq!(effects.created[0].repeat_interval_minutes, Some(1440));
    }
}
