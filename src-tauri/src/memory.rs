//! 以可读文档为记忆来源。主对话只取有限的常用信息和命中行；需要细节时由主会话按目录翻阅。
use crate::db::DbState;
use crate::memory_store::{self, Document};
use rusqlite::Connection;
use tauri::{AppHandle, Emitter, State};

#[tauri::command]
pub async fn list_memories(db_state: State<'_, DbState>) -> Result<Vec<Document>, String> {
    let conn = db_state.0.lock().await;
    memory_store::list(&conn).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn update_memory_document(
    app: AppHandle,
    db_state: State<'_, DbState>,
    id: String,
    body: String,
    revision: i64,
) -> Result<Document, String> {
    let saved = {
        let conn = db_state.0.lock().await;
        let doc = memory_store::get(&conn, &id).map_err(|_| "记忆文档不存在")?;
        if doc.revision != revision {
            return Err("记忆文档已有新版本，请重新读取后再保存".into());
        }
        memory_store::save(&conn, &doc, &body, "manual")?
    };
    let _ = app.emit("memory-documents-changed", ());
    Ok(saved)
}

pub fn context(conn: &Connection, query: &str, limit: usize) -> String {
    match memory_store::list(conn) {
        Ok(docs) => excerpt(&docs, query, limit),
        Err(error) => {
            log_warn!("读取记忆文档失败，继续对话：{error}");
            String::new()
        }
    }
}

/// 只匹配字面线索。按段落保留原文和来源，避免把整份文档在每轮对话中重复发送。
fn excerpt(docs: &[Document], query: &str, limit: usize) -> String {
    let query = query.chars().take(160).collect::<String>().to_lowercase();
    let mut clues = Vec::new();
    for token in query.split(|c: char| !c.is_alphanumeric()) {
        if token.is_ascii() {
            if token.len() >= 2 {
                clues.push(token.to_owned());
            }
        } else {
            let chars = token.chars().collect::<Vec<_>>();
            for pair in chars.windows(2) {
                let pair = pair.iter().collect::<String>();
                if ![
                    "我想", "可以", "什么", "你说", "还是", "记得", "喜欢", "我的", "我是", "以前",
                    "一下",
                ]
                .contains(&pair.as_str())
                {
                    clues.push(pair);
                }
            }
        }
        if clues.len() >= 32 {
            break;
        }
    }
    clues.truncate(32);
    let mut matches = Vec::new();
    let mut profile = Vec::new();
    let mut preferences = Vec::new();
    for doc in docs {
        for line in doc
            .body
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !memory_store::sensitive(line))
        {
            let hit = if clues.is_empty() {
                false
            } else {
                let lower = line.to_lowercase();
                clues.iter().any(|s| lower.contains(s))
            };
            if hit {
                matches.push((doc.title, line));
            } else if matches!(doc.id.as_str(), "preferences" | "profile") {
                let defaults = if doc.id == "preferences" {
                    &mut preferences
                } else {
                    &mut profile
                };
                if defaults.len() < 4 {
                    defaults.push((doc.title, line));
                }
            }
        }
    }
    let mut result = String::new();
    let mut remaining = limit;
    for (title, line) in matches.into_iter().chain(preferences).chain(profile) {
        if remaining <= title.chars().count() + 4 {
            break;
        }
        let row: String = format!("【{title}】{line}\n")
            .chars()
            .take(remaining.min(360))
            .collect();
        remaining -= row.chars().count();
        result.push_str(&row);
        if !result.ends_with('\n') && remaining > 0 {
            result.push('\n');
            remaining -= 1;
        }
    }
    result
}

/// 查询只接受预设文档键和可选原文关键字，无法把模型提供的字符串当成磁盘路径。
pub fn read_section(conn: &Connection, id: &str, keyword: &str) -> Result<String, String> {
    let doc = memory_store::get(conn, id).map_err(|_| "该记忆分类不存在")?;
    let keyword = keyword.trim().to_lowercase();
    let lines = doc
        .body
        .lines()
        .filter(|line| !memory_store::sensitive(line))
        .filter(|line| keyword.is_empty() || line.to_lowercase().contains(&keyword))
        .take(60)
        .collect::<Vec<_>>()
        .join("\n");
    if lines.trim().is_empty() {
        return Ok("没有相关记录".into());
    }
    Ok(lines.chars().take(2400).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excerpts_are_bounded_and_prioritize_matching_sections() {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        for (id, text) in [
            ("profile", "用户喜欢画画"),
            ("preferences", "不要叫我老板"),
            ("plans", "准备日语考试\n五月旅行"),
        ] {
            memory_store::save(
                &conn,
                &memory_store::get(&conn, id).unwrap(),
                text,
                "manual",
            )
            .unwrap();
        }
        let excerpt = context(&conn, "日语进度怎么样？", 20);
        assert!(excerpt.contains("日语考试"));
        assert!(!excerpt.contains("五月旅行"));
        assert!(excerpt.chars().count() <= 20);
        assert_eq!(read_section(&conn, "plans", "五月").unwrap(), "五月旅行");
        assert!(read_section(&conn, "../.env", "").is_err());
        assert!(!context(&conn, "", 100).contains("日语考试"));
        memory_store::save(
            &conn,
            &memory_store::get(&conn, "profile").unwrap(),
            "API_KEY=private",
            "manual",
        )
        .unwrap();
        assert!(!context(&conn, "", 500).contains("private"));
        assert!(!read_section(&conn, "profile", "")
            .unwrap()
            .contains("private"));
    }
}
