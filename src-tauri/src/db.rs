use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

pub struct DbState(pub Mutex<Connection>);

pub use crate::settings::{AppSettings, ToolHookToolText};
pub use crate::settings_store::{
    get_settings, save_settings, set_pet_outfit, toggle_proactive_enabled, toggle_study_enabled,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub role: String,
    pub content: String,
    #[serde(default)]
    pub japanese_text: Option<String>,
    #[serde(default)]
    pub emotion: Option<String>,
    pub trigger_type: String,
    pub created_at: i64,
    /// 会话隔离标识："main" 主会话 | "study" 学习会话。
    #[serde(default = "default_session")]
    pub session: String,
    /// 选择题视图（发给前端渲染，不含 correct_index；无题目时整个字段不序列化）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiz: Option<QuizView>,
}

fn default_session() -> String {
    "main".into()
}

pub use crate::study_store::*;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Todo {
    pub id: String,
    pub title: String,
    pub due_at_utc: i64,
    pub timezone: String,
    pub status: String,
    #[serde(default)]
    pub repeat_interval_minutes: Option<i64>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpServer {
    pub id: i64,
    pub name: String,
    /// "stdio" | "remote"
    pub transport: String,
    pub command: String,
    /// 空格分隔的参数（stdio 用）
    #[serde(serialize_with = "crate::mcp_config::hide_args")]
    pub args: String,
    /// 每行一条 KEY=VALUE（stdio 用）
    #[serde(serialize_with = "crate::mcp_config::hide_values")]
    pub env: String,
    #[serde(serialize_with = "crate::mcp_config::hide_url")]
    pub url: String,
    /// 每行一条 KEY=VALUE（remote 请求头用）
    #[serde(serialize_with = "crate::mcp_config::hide_values")]
    pub headers: String,
    /// 单次工具调用超时（秒）
    pub timeout_seconds: u32,
    pub enabled: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct McpServerInput {
    pub name: String,
    pub transport: String,
    pub command: String,
    pub args: String,
    pub env: String,
    pub url: String,
    pub headers: String,
    pub timeout_seconds: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentRun {
    pub id: i64,
    pub task: String,
    pub kind: String,
    pub session: String,
    /// "running" | "done" | "error" | "cancelled"
    pub status: String,
    pub summary: String,
    pub created_at: i64,
    pub finished_at: Option<i64>,
}

/// 单个分类的 API 消耗汇总（今日 / 累计两段）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageSummary {
    pub category: String,
    pub calls_today: i64,
    pub prompt_today: i64,
    pub completion_today: i64,
    pub calls_total: i64,
    pub prompt_total: i64,
    pub completion_total: i64,
}

pub use crate::schema::open;

const MESSAGE_COLUMNS: &str =
    "id, role, content, japanese_text, emotion, trigger_type, created_at, session, quiz_json";

/// 统一的消息行映射：quiz_json 解析失败时静默丢弃（不影响消息本体）。
fn row_to_message(r: &rusqlite::Row) -> rusqlite::Result<Message> {
    let quiz_json: Option<String> = r.get(8)?;
    Ok(Message {
        id: r.get(0)?,
        role: r.get(1)?,
        content: r.get(2)?,
        japanese_text: r.get(3)?,
        emotion: r.get(4)?,
        trigger_type: r.get(5)?,
        created_at: r.get(6)?,
        session: r.get(7)?,
        quiz: quiz_json.and_then(|json| serde_json::from_str(&json).ok()),
    })
}

pub fn insert_message(conn: &Connection, m: &Message) -> rusqlite::Result<()> {
    let quiz_json = m
        .quiz
        .as_ref()
        .map(|quiz| serde_json::to_string(quiz).unwrap_or_default());
    let session = if m.session.is_empty() {
        "main"
    } else {
        m.session.as_str()
    };
    conn.execute(
        "INSERT INTO messages(id, role, content, japanese_text, emotion, trigger_type, created_at, session, quiz_json) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?)",
        params![m.id, m.role, m.content, m.japanese_text, m.emotion, m.trigger_type, m.created_at, session, quiz_json],
    )?;
    Ok(())
}

/// 按会话读取最近消息（正序返回），供主循环按隔离设置分别加载主会话/学习会话历史。
pub fn list_messages_by_session(
    conn: &Connection,
    session: &str,
    limit: u32,
) -> rusqlite::Result<Vec<Message>> {
    let mut stmt = conn.prepare(&format!("SELECT {MESSAGE_COLUMNS} FROM (SELECT rowid AS _rid,* FROM messages WHERE session=? ORDER BY created_at DESC,rowid DESC LIMIT ?) ORDER BY created_at,_rid"))?;
    let messages = stmt
        .query_map(params![session, limit.min(500)], row_to_message)?
        .collect();
    messages
}

/// 学习历史页：学习会话消息 + 落在主会话里的复习出题/答题反馈（非隔离模式），按时间正序返回。
pub fn list_study_messages(conn: &Connection, limit: u32) -> rusqlite::Result<Vec<Message>> {
    let mut stmt = conn.prepare(&format!("SELECT {MESSAGE_COLUMNS} FROM (SELECT rowid AS _rid,* FROM messages WHERE session='study' OR trigger_type IN ('study_review','study_feedback') ORDER BY created_at DESC,rowid DESC LIMIT ?) ORDER BY created_at,_rid"))?;
    let messages = stmt.query_map([limit.min(500)], row_to_message)?.collect();
    messages
}

/// 主会话历史分页查询：包含用户输入、主会话回复（user_text/user_voice）
/// 以及 AI 主动发起的消息（提醒/主动搭话/工具提醒/任务转告），
/// 使用时间和消息 ID 定位上一页的首行，同一毫秒写入的多条消息仍能依次翻出。
pub fn list_main_session_messages(
    conn: &Connection,
    before: Option<i64>,
    before_id: Option<&str>,
    limit: u32,
) -> rusqlite::Result<Vec<Message>> {
    let before = before.unwrap_or(i64::MAX);
    let mut stmt = conn.prepare(
        // 注意：SQLite 的 SELECT * 不含 rowid 伪列，子查询需显式取出供外层排序。
        // 只取主会话消息：学习会话（session='study'）不混入历史页主会话标签。
        &format!("SELECT {MESSAGE_COLUMNS} FROM (\
         SELECT rowid AS _rid, * FROM messages \
         WHERE session='main' AND trigger_type IN ('user_text','user_voice','reminder_due','companion_tick','tool_hook','agent_followup','study_review','study_feedback') \
         AND (created_at,rowid) < (?1, COALESCE((SELECT rowid FROM messages WHERE id=?2),0)) \
         ORDER BY created_at DESC, rowid DESC LIMIT ?) ORDER BY created_at, _rid"),
    )?;
    let messages = stmt
        .query_map(
            params![before, before_id, limit.clamp(1, 500)],
            row_to_message,
        )?
        .collect();
    messages
}

pub fn observer_message_batch(
    conn: &Connection,
    limit: u32,
) -> rusqlite::Result<Vec<(i64, Message)>> {
    let last: i64 = conn.query_row(
        "SELECT last_message_rowid FROM memory_observer_state WHERE id=1",
        [],
        |r| r.get(0),
    )?;
    // 只用主会话的输入和对应回复计数，观察者会在发送前另行筛选用户原话。
    let mut stmt = conn.prepare("SELECT rowid,id,role,content,trigger_type,created_at FROM messages WHERE rowid>? AND session='main' AND trigger_type IN ('user_text','user_voice') ORDER BY rowid LIMIT ?")?;
    let rows = stmt
        .query_map(params![last, limit], |r| {
            Ok((
                r.get(0)?,
                Message {
                    id: r.get(1)?,
                    role: r.get(2)?,
                    content: r.get(3)?,
                    japanese_text: None,
                    emotion: None,
                    trigger_type: r.get(4)?,
                    created_at: r.get(5)?,
                    session: "main".into(),
                    quiz: None,
                },
            ))
        })?
        .collect();
    rows
}

pub fn advance_memory_observer(conn: &Connection, rowid: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE memory_observer_state SET last_message_rowid=MAX(last_message_rowid,?),updated_at=? WHERE id=1",
        params![rowid, chrono::Utc::now().timestamp_millis()],
    )?;
    Ok(())
}

pub use crate::reminder_store::{
    claim_due_reminder, create_todo, delete_todo, deliver_reminder, list_pending_todos,
};

pub use crate::schedule_store::{reset_proactive_schedule, reset_study_schedule};

fn row_to_mcp_server(r: &rusqlite::Row) -> rusqlite::Result<McpServer> {
    Ok(McpServer {
        id: r.get(0)?,
        name: r.get(1)?,
        transport: r.get(2)?,
        command: r.get(3)?,
        args: r.get(4)?,
        env: r.get(5)?,
        url: r.get(6)?,
        headers: r.get(7)?,
        enabled: r.get::<_, i32>(8)? != 0,
        created_at: r.get(9)?,
        updated_at: r.get(10)?,
        timeout_seconds: r.get(11)?,
    })
}

const MCP_SERVER_COLUMNS: &str =
    "id,name,transport,command,args,env,url,headers,enabled,created_at,updated_at,timeout_seconds";

pub fn list_mcp_servers(conn: &Connection) -> rusqlite::Result<Vec<McpServer>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {MCP_SERVER_COLUMNS} FROM mcp_servers ORDER BY id"
    ))?;
    let rows = stmt.query_map([], row_to_mcp_server)?.collect();
    rows
}

pub fn get_mcp_server(conn: &Connection, id: i64) -> rusqlite::Result<Option<McpServer>> {
    conn.query_row(
        &format!("SELECT {MCP_SERVER_COLUMNS} FROM mcp_servers WHERE id=?"),
        [id],
        row_to_mcp_server,
    )
    .optional()
}

pub fn insert_mcp_server(conn: &Connection, input: &McpServerInput) -> rusqlite::Result<McpServer> {
    let now = chrono::Utc::now().timestamp_millis();
    conn.execute(
        "INSERT INTO mcp_servers(name,transport,command,args,env,url,headers,enabled,created_at,updated_at,timeout_seconds) VALUES(?,?,?,?,?,?,?,1,?,?,?)",
        params![input.name, input.transport, input.command, input.args, input.env, input.url, input.headers, now, now, input.timeout_seconds],
    )?;
    let id = conn.last_insert_rowid();
    get_mcp_server(conn, id)?.ok_or_else(|| rusqlite::Error::QueryReturnedNoRows)
}

pub fn update_mcp_server(
    conn: &Connection,
    id: i64,
    input: &McpServerInput,
) -> rusqlite::Result<bool> {
    let now = chrono::Utc::now().timestamp_millis();
    let changed = conn.execute(
        "UPDATE mcp_servers SET name=?,transport=?,command=?,args=?,env=?,url=?,headers=?,updated_at=?,timeout_seconds=? WHERE id=?",
        params![input.name, input.transport, input.command, input.args, input.env, input.url, input.headers, now, input.timeout_seconds, id],
    )?;
    Ok(changed > 0)
}

pub fn delete_mcp_server(conn: &Connection, id: i64) -> rusqlite::Result<bool> {
    Ok(conn.execute("DELETE FROM mcp_servers WHERE id=?", [id])? > 0)
}

pub fn set_mcp_server_enabled(conn: &Connection, id: i64, enabled: bool) -> rusqlite::Result<bool> {
    let now = chrono::Utc::now().timestamp_millis();
    let changed = conn.execute(
        "UPDATE mcp_servers SET enabled=?,updated_at=? WHERE id=?",
        params![enabled as i32, now, id],
    )?;
    Ok(changed > 0)
}

pub fn insert_agent_run(
    conn: &Connection,
    task: &str,
    kind: &str,
    session: &str,
) -> rusqlite::Result<AgentRun> {
    let now = chrono::Utc::now().timestamp_millis();
    conn.execute("INSERT INTO agent_runs(task,kind,session,status,summary,created_at) VALUES(?,?,?,'running','',?)",
        params![task,kind,session,now])?;
    Ok(AgentRun {
        id: conn.last_insert_rowid(),
        task: task.into(),
        kind: kind.into(),
        session: session.into(),
        status: "running".into(),
        summary: String::new(),
        created_at: now,
        finished_at: None,
    })
}

pub fn active_agent_runs(conn: &Connection) -> rusqlite::Result<usize> {
    conn.query_row(
        "SELECT COUNT(*) FROM agent_runs WHERE status='running'",
        [],
        |r| r.get(0),
    )
}

pub fn agent_running(conn: &Connection, id: i64) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM agent_runs WHERE id=? AND status='running')",
        [id],
        |r| r.get(0),
    )
}

/// 取消和提交由 SQLite 决定先后；取消后到达的结果不得覆盖终态。
pub fn finish_agent_run(
    conn: &Connection,
    id: i64,
    status: &str,
    summary: &str,
) -> rusqlite::Result<bool> {
    let now = chrono::Utc::now().timestamp_millis();
    Ok(conn.execute(
        "UPDATE agent_runs SET status=?,summary=?,finished_at=? WHERE id=? AND status='running'",
        params![status, summary, now, id],
    )? == 1)
}

pub fn list_recent_agent_runs(
    conn: &Connection,
    limit: u32,
    session: Option<&str>,
) -> rusqlite::Result<Vec<AgentRun>> {
    let mut stmt = conn.prepare(
        "SELECT id,task,status,summary,created_at,finished_at,kind,session FROM agent_runs
         WHERE ?1 IS NULL OR session=?1 ORDER BY id DESC LIMIT ?2",
    )?;
    let rows = stmt
        .query_map(params![session, limit.min(50)], |r| {
            Ok(AgentRun {
                id: r.get(0)?,
                task: r.get(1)?,
                status: r.get(2)?,
                summary: r.get(3)?,
                created_at: r.get(4)?,
                finished_at: r.get(5)?,
                kind: r.get(6)?,
                session: r.get(7)?,
            })
        })?
        .collect();
    rows
}

/// 记录一次 API 调用消耗（ASR 等无 token 的调用传 0）。
pub fn insert_usage_event(
    conn: &Connection,
    category: &str,
    prompt_tokens: i64,
    completion_tokens: i64,
) -> rusqlite::Result<()> {
    let now = chrono::Utc::now().timestamp_millis();
    conn.execute(
        "INSERT INTO usage_events(created_at,category,prompt_tokens,completion_tokens) VALUES(?,?,?,?)",
        params![now, category, prompt_tokens, completion_tokens],
    )?;
    Ok(())
}

/// 使用系统本地日期，与历史时间、日限额保持一致。
pub fn local_day_start() -> i64 {
    chrono::Local::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|t| t.and_local_timezone(chrono::Local).earliest())
        .map(|t| t.timestamp_millis())
        .unwrap_or(0)
}

/// 按分类汇总消耗：today_start_ms 为当地当日 0 点的 UTC 毫秒时间戳。
pub fn summarize_usage(
    conn: &Connection,
    today_start_ms: i64,
) -> rusqlite::Result<Vec<UsageSummary>> {
    let mut stmt = conn.prepare(
        "SELECT category,
                COUNT(*),
                COALESCE(SUM(prompt_tokens),0),
                COALESCE(SUM(completion_tokens),0),
                COALESCE(SUM(CASE WHEN created_at >= ? THEN 1 ELSE 0 END),0),
                COALESCE(SUM(CASE WHEN created_at >= ? THEN prompt_tokens ELSE 0 END),0),
                COALESCE(SUM(CASE WHEN created_at >= ? THEN completion_tokens ELSE 0 END),0)
         FROM usage_events GROUP BY category",
    )?;
    let rows = stmt
        .query_map(
            params![today_start_ms, today_start_ms, today_start_ms],
            |r| {
                Ok(UsageSummary {
                    category: r.get(0)?,
                    calls_total: r.get(1)?,
                    prompt_total: r.get(2)?,
                    completion_total: r.get(3)?,
                    calls_today: r.get(4)?,
                    prompt_today: r.get(5)?,
                    completion_today: r.get(6)?,
                })
            },
        )?
        .collect();
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_events_summary_splits_today() {
        let dir = tempfile::tempdir().unwrap();
        let conn = open(&dir.path().join("test.db")).unwrap();
        let now = chrono::Utc::now().timestamp_millis();
        // 直接写入一条“昨天”的记录，验证今日/累计口径分离
        conn.execute(
            "INSERT INTO usage_events(created_at,category,prompt_tokens,completion_tokens) VALUES(?,?,?,?)",
            params![now - 86_460_000, "chat", 100i64, 10i64],
        )
        .unwrap();
        insert_usage_event(&conn, "chat", 200, 20).unwrap();
        insert_usage_event(&conn, "observer", 50, 5).unwrap();
        insert_usage_event(&conn, "asr", 0, 0).unwrap();
        let summaries = summarize_usage(&conn, now - 60_000).unwrap();
        let chat = summaries.iter().find(|s| s.category == "chat").unwrap();
        assert_eq!(chat.calls_total, 2);
        assert_eq!(chat.prompt_total, 300);
        assert_eq!(chat.completion_total, 30);
        assert_eq!(chat.calls_today, 1);
        assert_eq!(chat.prompt_today, 200);
        assert_eq!(chat.completion_today, 20);
        let observer = summaries.iter().find(|s| s.category == "observer").unwrap();
        assert_eq!(observer.calls_total, 1);
        assert_eq!(observer.calls_today, 1);
        let asr = summaries.iter().find(|s| s.category == "asr").unwrap();
        assert_eq!(asr.calls_total, 1);
        assert_eq!(asr.prompt_total, 0);
        assert_eq!(asr.completion_total, 0);
    }
    #[test]
    fn settings_and_messages_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let conn = open(&dir.path().join("test.db")).unwrap();
        let mut settings = get_settings(&conn).unwrap();
        assert_eq!(settings.pet_name, "洛琪希");
        assert!(!settings.autostart_enabled);
        // 学习模式字段默认值与回读校验。
        assert!(!settings.study_enabled);
        assert!(settings.study_isolated);
        assert!(settings.study_review_enabled);
        assert_eq!(settings.study_review_min_minutes, 30);
        assert_eq!(settings.study_review_max_minutes, 90);
        assert_eq!(settings.study_review_daily_limit, 8);
        settings.autostart_enabled = true;
        settings.study_enabled = true;
        settings.study_isolated = false;
        settings.study_review_min_minutes = 15;
        settings.study_review_max_minutes = 45;
        settings.study_review_daily_limit = 12;
        save_settings(&conn, &settings).unwrap();
        let loaded = get_settings(&conn).unwrap();
        assert!(loaded.autostart_enabled);
        assert!(loaded.study_enabled);
        assert!(!loaded.study_isolated);
        assert!(loaded.study_review_enabled);
        assert_eq!(loaded.study_review_min_minutes, 15);
        assert_eq!(loaded.study_review_max_minutes, 45);
        assert_eq!(loaded.study_review_daily_limit, 12);
        let m = Message {
            id: "1".into(),
            role: "user".into(),
            content: "hi".into(),
            japanese_text: None,
            emotion: None,
            trigger_type: "user_text".into(),
            created_at: 1,
            session: "main".into(),
            quiz: None,
        };
        insert_message(&conn, &m).unwrap();
        assert_eq!(
            list_messages_by_session(&conn, "main", 10).unwrap().len(),
            1
        );
    }

    /// 测试辅助：快速构造一条消息。
    fn msg(id: &str, role: &str, content: &str, trigger: &str, session: &str, at: i64) -> Message {
        Message {
            id: id.into(),
            role: role.into(),
            content: content.into(),
            japanese_text: None,
            emotion: None,
            trigger_type: trigger.into(),
            created_at: at,
            session: session.into(),
            quiz: None,
        }
    }

    #[test]
    fn study_scheduler_claim_and_day_rollover() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = open(&dir.path().join("test.db")).unwrap();
        let now = chrono::Utc::now().timestamp_millis();
        let mut settings = get_settings(&conn).unwrap();
        // 默认关闭：不可认领，重排后仍无计划。
        assert!(!crate::schedule_store::Plan::review(&settings)
            .claim(&mut conn, now, false)
            .unwrap());
        let next: Option<i64> = conn
            .query_row(
                "SELECT next_review_at FROM study_scheduler_state WHERE id=1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(next.is_none());
        // 开启后：首次 claim 只重排不出题，到点后才认领。
        settings.study_enabled = true;
        settings.study_review_min_minutes = 1;
        settings.study_review_max_minutes = 1;
        assert!(!crate::schedule_store::Plan::review(&settings)
            .claim(&mut conn, now, false)
            .unwrap());
        assert!(crate::schedule_store::Plan::review(&settings)
            .claim(&mut conn, now + 61_000, false)
            .unwrap());
        crate::schedule_store::Plan::review(&settings)
            .record_delivery(&conn, now + 61_000)
            .unwrap();
        // 认领后立即重排了下一次（1 分钟后），同一时刻不能连续认领。
        assert!(!crate::schedule_store::Plan::review(&settings)
            .claim(&mut conn, now + 61_000, false)
            .unwrap());
        // 每日上限：上限为 1 时，到点也不再认领。
        settings.study_review_daily_limit = 1;
        assert!(!crate::schedule_store::Plan::review(&settings)
            .claim(&mut conn, now + 122_000, false)
            .unwrap());
        // 日切换后计数清零恢复认领。
        assert!(crate::schedule_store::Plan::review(&settings)
            .claim(&mut conn, now + 86_400_000 + 61_000, false)
            .unwrap());
        // 关闭复习开关：重排清空计划。
        settings.study_review_enabled = false;
        reset_study_schedule(&conn, &settings, now).unwrap();
        let next: Option<i64> = conn
            .query_row(
                "SELECT next_review_at FROM study_scheduler_state WHERE id=1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(next.is_none());
    }

    #[test]
    fn session_isolation_for_history_and_observer() {
        let dir = tempfile::tempdir().unwrap();
        let conn = open(&dir.path().join("test.db")).unwrap();
        insert_message(&conn, &msg("u1", "user", "主会话", "user_text", "main", 1)).unwrap();
        insert_message(
            &conn,
            &msg("s1", "user", "学习会话", "user_text", "study", 2),
        )
        .unwrap();
        insert_message(
            &conn,
            &msg("r1", "assistant", "复习出题", "study_review", "study", 3),
        )
        .unwrap();
        // 主会话历史只含 main。
        let main = list_main_session_messages(&conn, None, None, 10).unwrap();
        assert_eq!(main.len(), 1);
        assert_eq!(main[0].content, "主会话");
        // 观察者只消费 main。
        let batch = observer_message_batch(&conn, 10).unwrap();
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].1.content, "主会话");
        // 学习历史含 study 会话与复习出题。
        let study = list_study_messages(&conn, 10).unwrap();
        assert_eq!(study.len(), 2);
        // 按 session 拉取。
        assert_eq!(
            list_messages_by_session(&conn, "study", 10).unwrap().len(),
            2
        );
        assert_eq!(
            list_messages_by_session(&conn, "main", 10).unwrap().len(),
            1
        );
    }

    #[test]
    fn message_quiz_json_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let conn = open(&dir.path().join("test.db")).unwrap();
        let mut m = msg("q1", "assistant", "来答一题", "study_review", "study", 1);
        m.quiz = Some(QuizView {
            quiz_id: "quiz-1".into(),
            question: "「食べる」的意思是？".into(),
            options: vec!["吃".into(), "喝".into(), "去".into()],
        });
        insert_message(&conn, &m).unwrap();
        let loaded = list_messages_by_session(&conn, "study", 1).unwrap();
        let quiz = loaded[0].quiz.as_ref().unwrap();
        assert_eq!(quiz.quiz_id, "quiz-1");
        assert_eq!(quiz.options.len(), 3);
        // 无题消息不携带 quiz 字段。
        insert_message(
            &conn,
            &msg("q2", "assistant", "普通消息", "companion_tick", "main", 2),
        )
        .unwrap();
        assert!(list_messages_by_session(&conn, "main", 1).unwrap()[0]
            .quiz
            .is_none());
    }

    #[test]
    fn todo_creates_and_claims_one_occurrence() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = open(&dir.path().join("test.db")).unwrap();
        let due = chrono::Utc::now().timestamp_millis() - 1;
        let todo = create_todo(&mut conn, "喝水", due, "Asia/Shanghai", None, None).unwrap();
        assert_eq!(list_pending_todos(&conn).unwrap().len(), 1);
        let claimed = claim_due_reminder(&mut conn, chrono::Utc::now().timestamp_millis())
            .unwrap()
            .unwrap();
        assert_eq!(claimed.todo_id, todo.id);
        assert!(
            claim_due_reminder(&mut conn, chrono::Utc::now().timestamp_millis())
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn recurring_todo_reschedules_after_delivery() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = open(&dir.path().join("test.db")).unwrap();
        let due = chrono::Utc::now().timestamp_millis() - 1;
        let _todo = create_todo(
            &mut conn,
            "站起来活动",
            due,
            "Asia/Shanghai",
            None,
            Some(30),
        )
        .unwrap();
        let claimed = claim_due_reminder(&mut conn, chrono::Utc::now().timestamp_millis())
            .unwrap()
            .unwrap();
        assert!(deliver_reminder(
            &mut conn,
            &claimed,
            &msg("r", "assistant", "提醒", "reminder_due", "main", due),
            None
        )
        .unwrap());
        // 循环待办保持 pending，且排好了下一次未来时间的 occurrence。
        let todos = list_pending_todos(&conn).unwrap();
        assert_eq!(todos.len(), 1);
        assert_eq!(todos[0].repeat_interval_minutes, Some(30));
        assert!(todos[0].due_at_utc > chrono::Utc::now().timestamp_millis());
        assert_eq!(todos[0].due_at_utc - due, 30 * 60_000);
        // 下一次还未到点，不能被 claim。
        assert!(
            claim_due_reminder(&mut conn, chrono::Utc::now().timestamp_millis())
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn delete_todo_blocks_future_claims() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = open(&dir.path().join("test.db")).unwrap();
        let due = chrono::Utc::now().timestamp_millis() - 1;
        let todo = create_todo(&mut conn, "喝水", due, "Asia/Shanghai", None, Some(30)).unwrap();
        assert!(delete_todo(&mut conn, &todo.id).unwrap());
        assert!(list_pending_todos(&conn).unwrap().is_empty());
        assert!(
            claim_due_reminder(&mut conn, chrono::Utc::now().timestamp_millis())
                .unwrap()
                .is_none()
        );
        // 重复删除返回 false。
        assert!(!delete_todo(&mut conn, &todo.id).unwrap());
    }

    #[test]
    fn stale_or_replayed_claim_never_duplicates_message_or_occurrence() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.db");
        let mut conn = open(&path).unwrap();
        create_todo(&mut conn, "测试", 1000, "Asia/Shanghai", None, Some(1)).unwrap();
        let first = claim_due_reminder(&mut conn, 1000).unwrap().unwrap();
        drop(conn);
        let mut conn = open(&path).unwrap();
        let second = claim_due_reminder(&mut conn, 121_000).unwrap().unwrap();
        let m = msg("m", "assistant", "提醒", "reminder_due", "main", 122_000);
        assert!(!deliver_reminder(&mut conn, &first, &m, None).unwrap());
        assert!(deliver_reminder(&mut conn, &second, &m, Some("超时")).unwrap());
        assert!(!deliver_reminder(&mut conn, &second, &m, None).unwrap());
        assert_eq!(
            list_messages_by_session(&conn, "main", 10).unwrap().len(),
            1
        );
        assert_eq!(
            conn.query_row(
                "SELECT COUNT(*) FROM reminder_occurrences WHERE status='pending'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            1
        );
    }

    #[test]
    fn deletion_during_generation_cancels_delivery_and_recurrence() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = open(&dir.path().join("test.db")).unwrap();
        for interval in [Some(30), None] {
            let todo = create_todo(&mut conn, "测试", 1, "Asia/Shanghai", None, interval).unwrap();
            let item = claim_due_reminder(&mut conn, 2).unwrap().unwrap();
            assert!(delete_todo(&mut conn, &todo.id).unwrap());
            let m = msg("m", "assistant", "提醒", "reminder_due", "main", 2);
            assert!(!deliver_reminder(&mut conn, &item, &m, None).unwrap());
        }
        assert!(list_messages_by_session(&conn, "main", 10)
            .unwrap()
            .is_empty());
        assert_eq!(
            conn.query_row("SELECT COUNT(*) FROM reminder_occurrences", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert_eq!(
            conn.query_row(
                "SELECT COUNT(*) FROM todos WHERE status='deleted'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            2
        );
    }

    #[test]
    fn failed_message_insert_rolls_back_the_delivery() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = open(&dir.path().join("test.db")).unwrap();
        create_todo(&mut conn, "测试", 1, "Asia/Shanghai", None, None).unwrap();
        let item = claim_due_reminder(&mut conn, 2).unwrap().unwrap();
        let mut m = msg("collision", "assistant", "提醒", "reminder_due", "main", 2);
        insert_message(&conn, &m).unwrap();
        assert!(deliver_reminder(&mut conn, &item, &m, None).is_err());
        assert_eq!(list_pending_todos(&conn).unwrap().len(), 1);
        m.id = "retry".into();
        assert!(deliver_reminder(&mut conn, &item, &m, None).unwrap());
        assert!(list_pending_todos(&conn).unwrap().is_empty());
    }

    #[test]
    fn mcp_server_crud_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let conn = open(&dir.path().join("test.db")).unwrap();
        let input = McpServerInput {
            name: "music".into(),
            transport: "remote".into(),
            command: String::new(),
            args: String::new(),
            env: String::new(),
            url: "http://127.0.0.1:9000/mcp".into(),
            headers: "X-Api-Key=abc".into(),
            timeout_seconds: 45,
        };
        let server = insert_mcp_server(&conn, &input).unwrap();
        assert!(server.enabled);
        assert_eq!(server.timeout_seconds, 45);
        assert_eq!(list_mcp_servers(&conn).unwrap().len(), 1);
        // 名称唯一约束
        assert!(insert_mcp_server(&conn, &input).is_err());
        set_mcp_server_enabled(&conn, server.id, false).unwrap();
        assert!(!get_mcp_server(&conn, server.id).unwrap().unwrap().enabled);
        let renamed = McpServerInput {
            name: "music2".into(),
            ..input
        };
        assert!(update_mcp_server(&conn, server.id, &renamed).unwrap());
        assert_eq!(
            get_mcp_server(&conn, server.id).unwrap().unwrap().name,
            "music2"
        );
        assert!(delete_mcp_server(&conn, server.id).unwrap());
        assert!(list_mcp_servers(&conn).unwrap().is_empty());
    }

    #[test]
    fn agent_run_lifecycle() {
        let dir = tempfile::tempdir().unwrap();
        let conn = open(&dir.path().join("test.db")).unwrap();
        let run = insert_agent_run(&conn, "查天气", "external", "main").unwrap();
        assert_eq!(run.status, "running");
        finish_agent_run(&conn, run.id, "done", "晴 25°C").unwrap();
        let runs = list_recent_agent_runs(&conn, 3, None).unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].status, "done");
        assert_eq!(runs[0].summary, "晴 25°C");
        assert!(runs[0].finished_at.is_some());
    }

    #[test]
    fn observer_batch_resumes_after_checkpoint() {
        let dir = tempfile::tempdir().unwrap();
        let conn = open(&dir.path().join("test.db")).unwrap();
        for index in 0..4 {
            insert_message(
                &conn,
                &Message {
                    id: index.to_string(),
                    role: if index % 2 == 0 { "user" } else { "assistant" }.into(),
                    content: format!("message {index}"),
                    japanese_text: None,
                    emotion: None,
                    trigger_type: "user_text".into(),
                    created_at: index,
                    session: "main".into(),
                    quiz: None,
                },
            )
            .unwrap();
        }
        let first = observer_message_batch(&conn, 2).unwrap();
        assert_eq!(first.len(), 2);
        advance_memory_observer(&conn, first.last().unwrap().0).unwrap();
        let second = observer_message_batch(&conn, 10).unwrap();
        assert_eq!(second.len(), 2);
        assert_eq!(second[0].1.content, "message 2");
    }

    #[test]
    fn main_session_history_filters_and_paginates() {
        let dir = tempfile::tempdir().unwrap();
        let conn = open(&dir.path().join("test.db")).unwrap();
        for index in 0..5 {
            insert_message(
                &conn,
                &Message {
                    id: format!("m{index}"),
                    role: if index % 2 == 0 { "user" } else { "assistant" }.into(),
                    content: format!("main {index}"),
                    japanese_text: None,
                    emotion: None,
                    trigger_type: "user_text".into(),
                    created_at: index * 10,
                    session: "main".into(),
                    quiz: None,
                },
            )
            .unwrap();
        }
        // 主动搭话消息（companion_tick）应被包含。
        insert_message(
            &conn,
            &Message {
                id: "p1".into(),
                role: "assistant".into(),
                content: "proactive".into(),
                japanese_text: None,
                emotion: None,
                trigger_type: "companion_tick".into(),
                created_at: 100,
                session: "main".into(),
                quiz: None,
            },
        )
        .unwrap();
        // 语音测试消息（voice_test）不属于会话历史，应被过滤。
        insert_message(
            &conn,
            &Message {
                id: "v1".into(),
                role: "assistant".into(),
                content: "voice test".into(),
                japanese_text: None,
                emotion: None,
                trigger_type: "voice_test".into(),
                created_at: 110,
                session: "main".into(),
                quiz: None,
            },
        )
        .unwrap();
        // 最新一页：2 条，返回正序（含主动搭话，不含语音测试）。
        let latest = list_main_session_messages(&conn, None, None, 2).unwrap();
        assert_eq!(latest.len(), 2);
        assert_eq!(latest[0].created_at, 40);
        assert_eq!(latest[1].created_at, 100);
        // 以页首 created_at 为游标向前翻页。
        let earlier =
            list_main_session_messages(&conn, Some(latest[0].created_at), Some(&latest[0].id), 10)
                .unwrap();
        assert_eq!(earlier.len(), 4);
        assert_eq!(earlier[0].created_at, 0);
        assert_eq!(earlier[3].created_at, 30);
    }

    #[test]
    fn pages_keep_all_messages_with_the_same_timestamp() {
        let dir = tempfile::tempdir().unwrap();
        let conn = open(&dir.path().join("test.db")).unwrap();
        for id in ["c", "a", "d", "b"] {
            insert_message(&conn, &msg(id, "user", "内容", "user_text", "main", 123)).unwrap();
        }
        let page = |id| list_main_session_messages(&conn, Some(123), Some(id), 2).unwrap();
        let latest = list_main_session_messages(&conn, None, None, 2).unwrap();
        assert_eq!(latest[0].id, "d");
        assert_eq!(latest[1].id, "b");
        assert_eq!(
            page("d").iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            ["c", "a"]
        );
        assert!(page("c").is_empty());
    }
}
