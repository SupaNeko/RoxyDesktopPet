//! 本地记忆文档。文档键固定，正文可分行编辑。版本号用于防止观察者或旧窗口覆盖新内容。
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

pub const DOCUMENTS: [(&str, &str); 5] = [
    ("profile", "基本信息"),
    ("preferences", "喜好与交流方式"),
    ("routines", "日常习惯"),
    ("plans", "计划与目标"),
    ("shared", "共同经历"),
];

pub const MAX_CHARS: usize = 32_000;

#[derive(Clone, Debug, Serialize)]
pub struct Document {
    pub id: String,
    pub title: &'static str,
    pub body: String,
    pub revision: i64,
    pub updated_at: i64,
    pub source: String,
    /// 人工编辑后，不能再把此前尚未整理的旧信息写回本篇文档。
    #[serde(skip)]
    pub manual_through: i64,
}

pub fn sensitive(line: &str) -> bool {
    let text = line.to_ascii_lowercase();
    [
        "密码",
        "验证码",
        "密钥",
        "api_key",
        "api key",
        "api-key",
        "apikey",
        "apisecret",
        "api-secret",
        "access token",
        "accesstoken",
        "token=",
        "token:",
        "token：",
        "token 是",
        "token是",
        "token =",
        "bearer ",
        "sk-",
        "password",
        "access_token",
        "authorization:",
        "api secret",
        "api_secret",
        "私钥",
        "口令",
        "登录码",
    ]
    .iter()
    .any(|value| text.contains(value))
}

fn title(id: &str) -> Option<&'static str> {
    DOCUMENTS
        .iter()
        .find_map(|(key, name)| (*key == id).then_some(*name))
}

fn has_table(conn: &Connection, name: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?)",
        [name],
        |r| r.get(0),
    )
}

/// 仅首次创建文档时合并旧的有效记忆和偏好总结。保留历史表，不复活已删除的记忆。
/// 之后即便用户清空文档也不能重新导入。调用方的启动事务保证版本切换不可分割。
pub fn initialize(conn: &Connection) -> rusqlite::Result<()> {
    let first: bool = conn.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM memory_documents)",
        [],
        |r| r.get(0),
    )?;
    let mut bodies = DOCUMENTS.map(|_| String::new());
    if first {
        // 迁移只读取原有记忆正文，首次启动不把整份旧聊天记录重新发给模型。
        conn.execute("UPDATE memory_observer_state SET last_message_rowid=COALESCE((SELECT MAX(rowid) FROM messages),0) WHERE id=1",[])?;
        if has_table(conn, "user_preference_summary")? {
            bodies[1] = conn
                .query_row(
                    "SELECT text FROM user_preference_summary WHERE id=1",
                    [],
                    |r| r.get(0),
                )
                .optional()?
                .unwrap_or_default();
        }
        if has_table(conn, "memories")? {
            let mut stmt = conn.prepare("SELECT memory_type,text FROM memories WHERE status='active' ORDER BY updated_at DESC,rowid DESC")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let kind: String = row.get(0)?;
                let text: String = row.get(1)?;
                if text.trim().is_empty() {
                    continue;
                }
                let index = match kind.as_str() {
                    "preference" => 1,
                    "habit" => 2,
                    "goal" => 3,
                    "experience" | "shared" | "shared_experience" | "relationship" => 4,
                    _ => 0,
                };
                let body = &mut bodies[index];
                if !body.is_empty() {
                    body.push('\n');
                }
                body.push_str("- ");
                body.push_str(text.trim());
            }
        }
    }
    let now = chrono::Utc::now().timestamp_millis();
    for ((id, _), body) in DOCUMENTS.into_iter().zip(bodies) {
        let source = if body.is_empty() {
            "initial"
        } else {
            "migration"
        };
        conn.execute(
            "INSERT OR IGNORE INTO memory_documents(id,body,updated_at,source) VALUES(?,?,?,?)",
            params![id, body, if body.is_empty() { 0 } else { now }, source],
        )?;
    }
    // 老版本的配置列中可能仍有凭据。只移除不再使用的配置，不改动任何历史正文。
    for name in [
        "qdrant_url",
        "embedding_base_url",
        "embedding_model",
        "embedding_api_key",
        "embedding_dimension",
    ] {
        let exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('app_settings') WHERE name=?)",
            [name],
            |r| r.get(0),
        )?;
        if exists {
            conn.execute(&format!("ALTER TABLE app_settings DROP COLUMN {name}"), [])?;
        }
    }
    Ok(())
}

pub fn get(conn: &Connection, id: &str) -> rusqlite::Result<Document> {
    let title = title(id).ok_or(rusqlite::Error::QueryReturnedNoRows)?;
    let mut stmt = conn.prepare_cached(
        "SELECT body,revision,updated_at,source,manual_through FROM memory_documents WHERE id=?",
    )?;
    stmt.query_row([id], |r| {
        Ok(Document {
            id: id.to_string(),
            title,
            body: r.get(0)?,
            revision: r.get(1)?,
            updated_at: r.get(2)?,
            source: r.get(3)?,
            manual_through: r.get(4)?,
        })
    })
}

pub fn list(conn: &Connection) -> rusqlite::Result<Vec<Document>> {
    DOCUMENTS.iter().map(|(id, _)| get(conn, id)).collect()
}

/// 文档只能由设置页或已完成来源与内容校验的观察者写入。
pub fn save(
    conn: &Connection,
    doc: &Document,
    body: &str,
    source: &str,
) -> Result<Document, String> {
    let body = body.replace("\r\n", "\n");
    let body = body.trim();
    if body.chars().count() > MAX_CHARS.max(doc.body.chars().count()) {
        return Err(format!("单份记忆文档不能超过 {MAX_CHARS} 字"));
    }
    let changed = conn.execute(
        "UPDATE memory_documents SET body=?1,revision=revision+1,updated_at=?2,source=?3,
            manual_through=CASE WHEN ?3='manual' THEN COALESCE((SELECT MAX(rowid) FROM messages),0) ELSE manual_through END
         WHERE id=?4 AND revision=?5",
        params![body,chrono::Utc::now().timestamp_millis(),source,doc.id,doc.revision],
    ).map_err(|e| e.to_string())?;
    if changed != 1 {
        return Err("记忆文档已有新版本，请重新读取后再保存".into());
    }
    get(conn, &doc.id).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_active_text_once_removes_settings_and_respects_later_clears() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy.db");
        let old = Connection::open(&path).unwrap();
        old.execute_batch(include_str!("schema.sql")).unwrap();
        old.execute_batch("
            INSERT INTO messages(id,role,content,trigger_type,created_at) VALUES('user','user','旧发言','user_text',1);
            CREATE TABLE memories(memory_type TEXT, text TEXT,status TEXT,updated_at INTEGER);
            INSERT INTO memories VALUES('fact','住在杭州','active',2),('habit','已删除','deleted',1),('goal','学习日语','active',3);
            CREATE TABLE user_preference_summary(id INTEGER PRIMARY KEY,text TEXT);
            INSERT INTO user_preference_summary VALUES(1,'喜欢茶');
            ALTER TABLE app_settings ADD COLUMN embedding_api_key TEXT NOT NULL DEFAULT '';
            ALTER TABLE app_settings ADD COLUMN qdrant_url TEXT;
        ").unwrap();
        drop(old);
        let conn = crate::db::open(&path).unwrap();
        assert!(crate::db::observer_message_batch(&conn, 30)
            .unwrap()
            .is_empty());
        let docs = list(&conn).unwrap();
        assert!(docs[0].body.contains("住在杭州"));
        assert!(docs[1].body.contains("喜欢茶"));
        assert!(docs[2].body.is_empty());
        assert!(docs[3].body.contains("学习日语"));
        assert_eq!(conn.query_row("SELECT COUNT(*) FROM pragma_table_info('app_settings') WHERE name IN ('qdrant_url','embedding_api_key')",[],|r|r.get::<_,i64>(0)).unwrap(),0);
        save(&conn, &docs[0], "", "manual").unwrap();
        assert!(save(&conn, &docs[0], "旧窗口内容", "manual").is_err());
        drop(conn);
        let conn = crate::db::open(&path).unwrap();
        assert!(crate::db::observer_message_batch(&conn, 30)
            .unwrap()
            .is_empty());
        assert!(get(&conn, "profile").unwrap().body.is_empty());
        assert_eq!(
            get(&conn, "plans")
                .unwrap()
                .body
                .matches("学习日语")
                .count(),
            1
        );
        assert!(get(&conn, "未知").is_err());
    }
}
