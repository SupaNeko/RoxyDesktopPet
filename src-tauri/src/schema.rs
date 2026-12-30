//! SQLite 启动与迁移。基础表、兼容列、索引和默认配置要么全部生效，要么原样回滚。
use crate::db::{AppSettings, ToolHookToolText};
use rusqlite::{params, Connection, OpenFlags, TransactionBehavior};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    time::Duration,
};

/// 旧库可能还有 WAL 中未合并的提交。先完成检查点并关闭连接，失败时继续使用原库，
/// 避免出现空的新库遮住历史数据。
pub fn database_path(dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("创建数据目录失败：{e}"))?;
    let path = dir.join("roxydesktoppet.db");
    let legacy = dir.join("chatpet.db");
    if path.try_exists().map_err(|e| e.to_string())?
        || !legacy.try_exists().map_err(|e| e.to_string())?
    {
        return Ok(path);
    }
    let migrate = || -> Result<(), String> {
        let conn = Connection::open_with_flags(&legacy, OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(|e| e.to_string())?;
        let busy: i64 = conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))
            .map_err(|e| e.to_string())?;
        if busy != 0 {
            return Err("数据库正在使用中".into());
        }
        conn.close().map_err(|(_, e)| e.to_string())?;
        // 多实例同时启动时不能覆盖另一个实例已经迁好的数据库。
        if path.try_exists().map_err(|e| e.to_string())? {
            return Ok(());
        }
        std::fs::rename(&legacy, &path).map_err(|e| e.to_string())
    };
    if let Err(error) = migrate() {
        if path.try_exists().map_err(|e| e.to_string())? {
            return Ok(path);
        }
        if !legacy.try_exists().map_err(|e| e.to_string())? {
            return Err(error);
        }
        log_warn!("旧数据库更名失败，继续使用原数据库：{error}");
        return Ok(legacy);
    }
    log_info!("旧数据库已迁移为 roxydesktoppet.db");
    Ok(path)
}

pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    }
    let mut conn = Connection::open(path)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(include_str!("schema.sql"))?;
    ensure_columns(
        &tx,
        "app_settings",
        &[
            "microphone_device_name TEXT",
            "asr_app_id TEXT NOT NULL DEFAULT ''",
            "asr_api_key TEXT NOT NULL DEFAULT ''",
            "asr_api_secret TEXT NOT NULL DEFAULT ''",
            "proactive_enabled INTEGER NOT NULL DEFAULT 0",
            "proactive_min_minutes INTEGER NOT NULL DEFAULT 45",
            "proactive_max_minutes INTEGER NOT NULL DEFAULT 120",
            "proactive_daily_limit INTEGER NOT NULL DEFAULT 6",
            "memory_observer_enabled INTEGER NOT NULL DEFAULT 1",
            "memory_observer_interval INTEGER NOT NULL DEFAULT 30",
            "voice_output_mode TEXT NOT NULL DEFAULT 'disabled'",
            "voice_vram_guard INTEGER NOT NULL DEFAULT 1",
            "voice_pause_fullscreen INTEGER NOT NULL DEFAULT 0",
            "voice_idle_minutes INTEGER NOT NULL DEFAULT 0",
            "tool_hook_enabled INTEGER NOT NULL DEFAULT 0",
            "tool_hook_mode TEXT NOT NULL DEFAULT 'fixed'",
            "tool_hook_port INTEGER NOT NULL DEFAULT 34125",
            "tool_hook_token TEXT NOT NULL DEFAULT ''",
            "tool_hook_token_enabled INTEGER NOT NULL DEFAULT 1",
            "tool_hook_fixed_text TEXT NOT NULL DEFAULT ''",
            "tool_hook_fixed_voice_text TEXT NOT NULL DEFAULT ''",
            "tool_hook_tool_texts TEXT NOT NULL DEFAULT ''",
            "tool_hook_include_last_message INTEGER NOT NULL DEFAULT 1",
            "tool_hook_min_interval_minutes INTEGER NOT NULL DEFAULT 10",
            "tool_hook_daily_limit INTEGER NOT NULL DEFAULT 20",
            "tool_hook_debounce_seconds INTEGER NOT NULL DEFAULT 0",
            "tool_hook_voice_enabled INTEGER NOT NULL DEFAULT 1",
            "system_status_enabled INTEGER NOT NULL DEFAULT 0",
            "taskbar_apps_enabled INTEGER NOT NULL DEFAULT 0",
            "now_playing_enabled INTEGER NOT NULL DEFAULT 0",
            "voice_input_mode TEXT NOT NULL DEFAULT 'disabled'",
            "push_to_talk_shortcut TEXT NOT NULL DEFAULT ''",
            "pet_show_on_fullscreen INTEGER NOT NULL DEFAULT 1",
            "pet_outfit TEXT NOT NULL DEFAULT 'default'",
            "pet_head TEXT NOT NULL DEFAULT 'hat' CHECK (pet_head IN ('hat','bare','cat'))",
            "pet_auto_move INTEGER NOT NULL DEFAULT 1 CHECK (pet_auto_move IN (0,1))",
            "search_provider TEXT NOT NULL DEFAULT ''",
            "search_api_key TEXT NOT NULL DEFAULT ''",
            "search_base_url TEXT NOT NULL DEFAULT ''",
            "agent_max_tool_rounds INTEGER NOT NULL DEFAULT 30",
            "autostart_enabled INTEGER NOT NULL DEFAULT 0",
            "study_enabled INTEGER NOT NULL DEFAULT 0",
            "study_isolated INTEGER NOT NULL DEFAULT 1",
            "study_review_enabled INTEGER NOT NULL DEFAULT 1",
            "study_review_min_minutes INTEGER NOT NULL DEFAULT 30",
            "study_review_max_minutes INTEGER NOT NULL DEFAULT 90",
            "study_review_daily_limit INTEGER NOT NULL DEFAULT 8",
            "study_quiz_types TEXT NOT NULL DEFAULT 'meaning,spelling,reading'",
            "study_continuous_enabled INTEGER NOT NULL DEFAULT 0",
            "study_quiz_ttl_seconds INTEGER NOT NULL DEFAULT 60",
        ],
    )?;
    ensure_columns(
        &tx,
        "companion_topics",
        &["source_key TEXT NOT NULL DEFAULT ''"],
    )?;
    ensure_columns(
        &tx,
        "memory_documents",
        &["manual_through INTEGER NOT NULL DEFAULT 0"],
    )?;
    ensure_columns(
        &tx,
        "words",
        &[
            "example TEXT NOT NULL DEFAULT ''",
            "example_zh TEXT NOT NULL DEFAULT ''",
            "origin TEXT NOT NULL DEFAULT 'xlsx'",
            "customized INTEGER NOT NULL DEFAULT 0",
            "archived_at INTEGER",
            "missing_from_sheet INTEGER NOT NULL DEFAULT 0",
            "mastery_override TEXT",
            "next_review_at INTEGER",
            "first_studied_at INTEGER",
            "revision INTEGER NOT NULL DEFAULT 0",
        ],
    )?;
    ensure_columns(
        &tx,
        "agent_runs",
        &[
            "kind TEXT NOT NULL DEFAULT 'external'",
            "session TEXT NOT NULL DEFAULT 'main'",
        ],
    )?;
    // 中途退出可能已执行过外部操作，重启只标明中断，绝不重放。
    tx.execute(
        "UPDATE agent_runs SET status='error',summary='应用退出时任务中断，未自动重试。',finished_at=? WHERE status='running'",
        [chrono::Utc::now().timestamp_millis()],
    )?;
    tx.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_words_review ON words(group_id,archived_at,next_review_at);
         CREATE INDEX IF NOT EXISTS idx_words_first_studied ON words(group_id,first_studied_at);
         CREATE INDEX IF NOT EXISTS idx_quiz_group_answers ON quiz_records(group_id,answered_at);
         UPDATE words SET first_studied_at=last_reviewed_at WHERE first_studied_at IS NULL AND last_reviewed_at IS NOT NULL;
         CREATE INDEX IF NOT EXISTS idx_agent_session ON agent_runs(session,id);
         CREATE VIEW IF NOT EXISTS learning_words AS
         SELECT w.*, COALESCE(mastery_override, CASE
            WHEN streak>=2 THEN 'mastered'
            WHEN last_outcome='wrong' THEN 'forgotten'
            WHEN correct_count+wrong_count>0 THEN 'shaky'
            ELSE 'unlearned' END) AS mastery
         FROM words w;",
    )?;
    ensure_columns(
        &tx,
        "learning_profile",
        &["generation INTEGER NOT NULL DEFAULT 0"],
    )?;
    let needs_snapshots:bool=tx.query_row("SELECT NOT EXISTS(SELECT 1 FROM pragma_table_info('quiz_records') WHERE name='word_snapshot')",[],|r|r.get(0))?;
    ensure_columns(
        &tx,
        "quiz_records",
        &[
            "word_snapshot TEXT NOT NULL DEFAULT ''",
            "kana_snapshot TEXT NOT NULL DEFAULT ''",
            "meaning_snapshot TEXT NOT NULL DEFAULT ''",
            "closed INTEGER NOT NULL DEFAULT 0",
        ],
    )?;
    if needs_snapshots {
        tx.execute("UPDATE quiz_records AS q SET word_snapshot=w.word,kana_snapshot=w.kana,meaning_snapshot=w.meaning
            FROM words w WHERE q.word_id=w.id AND q.group_id=w.group_id",[])?;
    }
    ensure_columns(
        &tx,
        "messages",
        &[
            "japanese_text TEXT",
            "emotion TEXT",
            "session TEXT NOT NULL DEFAULT 'main'",
            "quiz_json TEXT",
        ],
    )?;
    ensure_columns(&tx, "todos", &["repeat_interval_minutes INTEGER"])?;
    ensure_columns(
        &tx,
        "mcp_servers",
        &[
            "headers TEXT NOT NULL DEFAULT ''",
            "timeout_seconds INTEGER NOT NULL DEFAULT 120",
        ],
    )?;
    tx.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_messages_trigger ON messages(session, trigger_type, created_at);
         CREATE INDEX IF NOT EXISTS idx_messages_session_created ON messages(session, created_at);
         CREATE INDEX IF NOT EXISTS idx_quizzes_created ON quiz_records(created_at);
         CREATE INDEX IF NOT EXISTS idx_quizzes_pending ON quiz_records(created_at) WHERE selected_index IS NULL;
         CREATE INDEX IF NOT EXISTS idx_todos_pending ON todos(status, due_at_utc);",
    )?;
    let d = AppSettings::default();
    tx.execute(
        "INSERT OR IGNORE INTO app_settings(id, pet_name, persona, user_name, api_base_url, api_model, voice_output_enabled) VALUES(1, ?, ?, ?, ?, ?, ?)",
        params![d.pet_name, d.persona, d.user_name, d.api_base_url, d.api_model, d.voice_output_enabled],
    )?;
    seed_tool_hook_tool_texts(&tx)?;
    crate::memory_store::initialize(&tx)?;
    tx.commit()?;
    Ok(conn)
}

/// 仅接受本模块的静态列定义，避免在 SQL 标识符中拼接外部输入。
fn ensure_columns(
    conn: &Connection,
    table: &'static str,
    definitions: &[&'static str],
) -> rusqlite::Result<()> {
    let mut stmt = conn.prepare("SELECT name FROM pragma_table_info(?)")?;
    let columns = stmt
        .query_map([table], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<HashSet<_>>>()?;
    for definition in definitions {
        let name = definition
            .split_ascii_whitespace()
            .next()
            .expect("列定义不能为空");
        if !columns.contains(name) {
            conn.execute(&format!("ALTER TABLE {table} ADD COLUMN {definition}"), [])?;
        }
    }
    Ok(())
}

/// 一次性迁移：旧的全局固定文本拆分为各工具的独立配置。
/// 仅当用户自定义过旧文本（非空且不等于旧默认模板）或填写过语音文本时才复制，
/// 否则让各工具直接使用注册表中新的默认语句。
fn seed_tool_hook_tool_texts(conn: &Connection) -> rusqlite::Result<()> {
    let (current, legacy_text, legacy_voice): (String, String, String) = conn.query_row(
        "SELECT tool_hook_tool_texts, tool_hook_fixed_text, tool_hook_fixed_voice_text FROM app_settings WHERE id=1",
        [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    if !current.trim().is_empty() {
        return Ok(());
    }
    const LEGACY_DEFAULT: &str = "你在 {tool} 里 {project} 的任务已经完成了。";
    let customized = !legacy_text.trim().is_empty() && legacy_text.trim() != LEGACY_DEFAULT;
    if !customized && legacy_voice.trim().is_empty() {
        return Ok(());
    }
    let mut map = HashMap::new();
    for tool in crate::tool_hook_config::TOOLS {
        map.insert(
            tool.id.to_string(),
            ToolHookToolText {
                fixed_text: if customized {
                    legacy_text.trim().to_string()
                } else {
                    String::new()
                },
                fixed_voice_text: legacy_voice.trim().to_string(),
            },
        );
    }
    let json = serde_json::to_string(&map)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    conn.execute(
        "UPDATE app_settings SET tool_hook_tool_texts=? WHERE id=1",
        params![json],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_database_keeps_messages_and_custom_hook_text_after_two_opens() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("chatpet.db");
        let old = Connection::open(&legacy).unwrap();
        old.execute_batch("
            PRAGMA journal_mode=WAL;
            CREATE TABLE messages(id TEXT PRIMARY KEY, role TEXT, content TEXT, trigger_type TEXT, created_at INTEGER);
            INSERT INTO messages VALUES('u1', 'user', '保留我', 'user_text', 1);
            CREATE TABLE app_settings(id INTEGER PRIMARY KEY, pet_name TEXT, persona TEXT, user_name TEXT, api_base_url TEXT, api_model TEXT, voice_output_enabled INTEGER, tool_hook_fixed_text TEXT);
            INSERT INTO app_settings VALUES(1,'旧角色','','原名字','','',0,'旧提示');
        ").unwrap();
        drop(old);
        for _ in 0..2 {
            let path = database_path(dir.path()).unwrap();
            assert!(path.ends_with("roxydesktoppet.db"));
            let conn = open(&path).unwrap();
            let settings = crate::db::get_settings(&conn).unwrap();
            assert_eq!(settings.user_name, "原名字");
            assert!(settings.voice_vram_guard);
            assert!(!settings.voice_pause_fullscreen);
            assert_eq!(settings.voice_idle_minutes, 0);
            assert_eq!(settings.voice_output_mode, "disabled");
            assert!(settings.study_isolated);
            assert_eq!(
                settings.tool_hook_tool_texts.len(),
                crate::tool_hook_config::TOOLS.len()
            );
            assert!(settings
                .tool_hook_tool_texts
                .values()
                .all(|t| t.fixed_text == "旧提示"));
            let messages = crate::db::list_messages_by_session(&conn, "main", 10).unwrap();
            assert_eq!(messages.len(), 1);
            assert_eq!(messages[0].content, "保留我");
            assert_eq!(
                conn.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
                    .unwrap(),
                "ok"
            );
        }
        assert!(!legacy.exists());
    }

    #[test]
    fn existing_new_database_wins_without_touching_the_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let new = database_path(dir.path()).unwrap();
        drop(open(&new).unwrap());
        let old = dir.path().join("chatpet.db");
        std::fs::write(&old, b"legacy").unwrap();
        assert_eq!(database_path(dir.path()).unwrap(), new);
        assert_eq!(std::fs::read(old).unwrap(), b"legacy");
    }

    #[test]
    fn migration_failure_leaves_no_partial_tables_or_columns() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.db");
        let old = Connection::open(&path).unwrap();
        old.execute_batch("CREATE TABLE app_settings(id INTEGER PRIMARY KEY);")
            .unwrap();
        drop(old);
        assert!(open(&path).is_err());
        let conn = Connection::open(&path).unwrap();
        assert_eq!(
            conn.query_row(
                "SELECT count(*) FROM pragma_table_info('app_settings')",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            1
        );
        assert_eq!(
            conn.query_row(
                "SELECT count(*) FROM sqlite_master WHERE name='messages'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
    }
}
