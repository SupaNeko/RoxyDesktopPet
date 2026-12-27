//! 单词组、掌握度和答题记录，所有会改变统计的操作都在本地完成。
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
/// 发给前端的选题视图：刻意不含 correct_index，判定完全在 Rust 端完成。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuizView {
    pub quiz_id: String,
    pub question: String,
    pub options: Vec<String>,
}

/// 文件名为空的组是本机词本，其余按 xlsx 文件名识别。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WordGroup {
    pub id: String,
    pub name: String,
    pub file_name: String,
    pub enabled: bool,
    pub word_count: i64,
    /// 各掌握度计数（统计派生，供设置页进度条展示）。
    pub mastered: i64,
    pub shaky: i64,
    pub forgotten: i64,
    pub unlearned: i64,
    /// 对应的 xlsx 文件已不在 wordgroups 目录中。
    pub file_missing: bool,
}

/// 答题计数永远来自真实作答，用户自评以单独字段覆盖派生的掌握度。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WordItem {
    pub id: i64,
    pub group_id: String,
    pub word: String,
    pub kana: String,
    pub meaning: String,
    pub correct_count: i64,
    pub wrong_count: i64,
    pub streak: i64,
    pub last_outcome: Option<String>,
    pub last_reviewed_at: Option<i64>,
    /// 派生掌握度标签：已掌握 / 勉强记得 / 不记得 / 未学。
    pub mastery: String,
    pub example: String,
    pub example_zh: String,
    pub archived_at: Option<i64>,
    pub next_review_at: Option<i64>,
    pub revision: i64,
    pub mastery_override: Option<String>,
    pub origin: String,
    pub customized: bool,
}

/// 选题作答记录：出题即插入（selected_index 为空），作答时回填。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuizRecord {
    #[serde(rename = "quiz_id")]
    pub id: String,
    pub word_id: i64,
    pub group_id: String,
    pub quiz_type: String,
    pub question: String,
    pub options: Vec<String>,
    pub correct_index: i64,
    pub selected_index: Option<i64>,
    pub is_correct: Option<bool>,
    /// 出题来源："chat" 主会话/学习会话对话中出题 | "study_review" 主动复习出题。
    pub source: String,
    pub created_at: i64,
    pub answered_at: Option<i64>,
    /// 出题时的目标词快照，重导入改义或删除后仍能回顾。
    #[serde(default)]
    pub word: String,
    #[serde(default)]
    pub kana: String,
    #[serde(default)]
    pub meaning: String,
}

/// answer_quiz_record 的结果：already_answered=true 表示重复作答，直接返回已落库的结果。
#[derive(Debug, Clone)]
pub struct QuizAnswerResult {
    pub record: QuizRecord,
    pub already_answered: bool,
}

// ---------- 日语学习模式：单词组 / 单词 / 选题记录 / 复习调度 ----------

/// 重导入一个单词组（id 即组名）：按（单词+假名）自然键合并——已有词保留学习统计并更新中文意思，
/// 文件中移除的词暂存到回收站，再出现时恢复原 ID 和学习记录。人工或 Agent 的移除不会被文件复活。
/// 组不存在则新建（默认未启用）。绝不能整表删词重插，否则统计与题目关联会随 id 变化全部丢失。
/// 整批扫描由 ImportBatch::apply 统一提交。
pub fn upsert_word_group(
    tx: &Connection,
    name: &str,
    file_name: &str,
    words: &[(String, String, String)],
) -> rusqlite::Result<()> {
    let now = chrono::Utc::now().timestamp_millis();
    tx.execute(
        "INSERT OR IGNORE INTO word_groups(id,name,file_name,enabled,word_count,imported_at,file_missing) VALUES(?,?,?,0,0,?,0)",
        params![name,name,file_name,now],
    )?;
    let mut seen = std::collections::HashSet::new();
    {
        let mut save = tx.prepare(
            "INSERT INTO words(group_id,word,kana,meaning) VALUES(?,?,?,?)
            ON CONFLICT(group_id,word,kana) DO UPDATE SET meaning=excluded.meaning,revision=words.revision+1,
                archived_at=NULL,missing_from_sheet=0
            WHERE words.origin='xlsx' AND words.customized=0
              AND (words.missing_from_sheet=1 OR (words.archived_at IS NULL AND words.meaning<>excluded.meaning))",
        )?;
        for (word, kana, meaning) in words {
            if seen.insert((word.as_str(), kana.as_str())) {
                save.execute(params![name, word, kana, meaning])?;
            }
        }
    }
    // 文件只管理未被本地修改的导入词。本地新增、用户删改和学习记录不被下次扫描覆盖。
    let existing: Vec<(i64, String, String)> = tx
        .prepare("SELECT id, word, kana FROM words WHERE group_id=? AND origin='xlsx' AND customized=0 AND archived_at IS NULL")?
        .query_map([name], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, word, kana) in existing {
        if !seen.contains(&(word.as_str(), kana.as_str())) {
            tx.execute("UPDATE words SET archived_at=?,missing_from_sheet=1,revision=revision+1 WHERE id=?",params![now,id])?;
        }
    }
    tx.execute("UPDATE quiz_records SET closed=1 WHERE group_id=? AND selected_index IS NULL AND closed=0
        AND NOT EXISTS (SELECT 1 FROM words w WHERE w.id=quiz_records.word_id AND w.group_id=quiz_records.group_id AND w.archived_at IS NULL
            AND w.word=quiz_records.word_snapshot AND w.kana=quiz_records.kana_snapshot AND w.meaning=quiz_records.meaning_snapshot)",[name])?;
    // word_count 以实际入库（去重后）的数量为准。
    tx.execute(
        "UPDATE word_groups SET file_name=?, word_count=(SELECT COUNT(*) FROM words WHERE group_id=? AND archived_at IS NULL), imported_at=?, file_missing=0 WHERE id=?",
        params![file_name, name, now, name],
    )?;
    Ok(())
}

/// 标记组文件是否已从 wordgroups 目录消失（保留 DB 记录与统计数据）。
pub fn mark_word_group_missing(
    conn: &Connection,
    group_id: &str,
    missing: bool,
) -> rusqlite::Result<()> {
    if missing {
        conn.execute("UPDATE quiz_records SET closed=1 WHERE group_id=? AND selected_index IS NULL AND closed=0",[group_id])?;
    }
    conn.execute(
        "UPDATE word_groups SET file_missing=? WHERE id=?",
        params![missing as i32, group_id],
    )?;
    Ok(())
}

fn row_to_word_item(r: &rusqlite::Row) -> rusqlite::Result<WordItem> {
    Ok(WordItem {
        id: r.get(0)?,
        group_id: r.get(1)?,
        word: r.get(2)?,
        kana: r.get(3)?,
        meaning: r.get(4)?,
        correct_count: r.get(5)?,
        wrong_count: r.get(6)?,
        streak: r.get(7)?,
        last_outcome: r.get(8)?,
        last_reviewed_at: r.get(9)?,
        mastery: r.get(10)?,
        example: r.get(11)?,
        example_zh: r.get(12)?,
        archived_at: r.get(13)?,
        next_review_at: r.get(14)?,
        revision: r.get(15)?,
        mastery_override: r.get(16)?,
        origin: r.get(17)?,
        customized: r.get(18)?,
    })
}

const WORD_COLUMNS: &str = "id, group_id, word, kana, meaning, correct_count, wrong_count, streak,
    last_outcome, last_reviewed_at, mastery, example, example_zh, archived_at, next_review_at,
    revision, mastery_override, origin, customized";

pub fn word_by_id(conn: &Connection, id: i64) -> rusqlite::Result<WordItem> {
    conn.query_row(
        &format!("SELECT {WORD_COLUMNS} FROM learning_words WHERE id=?"),
        [id],
        row_to_word_item,
    )
}

pub fn archived_words(conn: &Connection) -> rusqlite::Result<Vec<WordItem>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {WORD_COLUMNS} FROM learning_words WHERE archived_at IS NOT NULL ORDER BY archived_at DESC,id DESC"
    ))?;
    let rows = stmt.query_map([], row_to_word_item)?.collect();
    rows
}

/// 单词组列表（含各掌握度计数与文件缺失标记），供设置页展示。
pub fn list_word_groups(conn: &Connection) -> rusqlite::Result<Vec<WordGroup>> {
    word_groups(conn, false)
}

pub fn enabled_group(conn: &Connection) -> rusqlite::Result<Option<WordGroup>> {
    Ok(word_groups(conn, true)?.into_iter().next())
}

fn word_groups(conn: &Connection, enabled_only: bool) -> rusqlite::Result<Vec<WordGroup>> {
    let mut stmt = conn.prepare(
        "SELECT g.id,g.name,g.file_name,g.enabled,COUNT(w.id),g.file_missing,
            COUNT(*) FILTER (WHERE w.mastery='mastered'),
            COUNT(*) FILTER (WHERE w.mastery='forgotten'),
            COUNT(*) FILTER (WHERE w.mastery='shaky'),
            COUNT(*) FILTER (WHERE w.mastery='unlearned')
         FROM word_groups g LEFT JOIN learning_words w ON w.group_id=g.id AND w.archived_at IS NULL
         WHERE NOT ?1 OR (g.enabled=1 AND g.file_missing=0)
         GROUP BY g.id ORDER BY g.enabled DESC, g.name",
    )?;
    let rows = stmt
        .query_map([enabled_only], |r| {
            Ok(WordGroup {
                id: r.get(0)?,
                name: r.get(1)?,
                file_name: r.get(2)?,
                enabled: r.get::<_, i32>(3)? != 0,
                word_count: r.get(4)?,
                file_missing: r.get::<_, i32>(5)? != 0,
                mastered: r.get(6)?,
                forgotten: r.get(7)?,
                shaky: r.get(8)?,
                unlearned: r.get(9)?,
            })
        })?
        .collect();
    rows
}

/// 组内全部单词（按导入顺序），掌握度标签查询时派生。
pub fn list_words(conn: &Connection, group_id: &str) -> rusqlite::Result<Vec<WordItem>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {WORD_COLUMNS} FROM learning_words WHERE group_id=? AND archived_at IS NULL ORDER BY id"
    ))?;
    let rows = stmt.query_map([group_id], row_to_word_item)?.collect();
    rows
}

/// 按当前要求取一小段词本。优先保留点名词、薄弱词和欠缺例句的词。
pub fn learning_material(
    conn: &Connection,
    group: &str,
    text: &str,
    limit: u32,
) -> rusqlite::Result<Vec<WordItem>> {
    let mut query = conn.prepare(&format!(
        "SELECT {WORD_COLUMNS} FROM learning_words WHERE group_id=?1 AND archived_at IS NULL
        ORDER BY (instr(?2,word)>0 OR instr(?2,kana)>0) DESC, (mastery='forgotten') DESC,
        (example='') DESC, id LIMIT ?3"
    ))?;
    let rows = query
        .query_map(params![group, text, limit], row_to_word_item)?
        .collect();
    rows
}

/// 候选集不按排序截断，确保同形异读不会因为位于词表末尾而漏判。
pub fn mentioned_words(
    conn: &Connection,
    group: &str,
    text: &str,
    recent: Option<i64>,
    archived: bool,
) -> rusqlite::Result<Vec<WordItem>> {
    let mut query=conn.prepare(&format!(
        "SELECT {WORD_COLUMNS} FROM learning_words WHERE group_id=?1 AND (archived_at IS NOT NULL)=?2
         AND (id=?3 OR instr(?4,word)>0 OR instr(?4,kana)>0)"
    ))?;
    let rows = query
        .query_map(params![group, archived, recent, text], row_to_word_item)?
        .collect();
    rows
}

/// 单选启用单词组：事务内先全部取消再启用目标组；组不存在时报错。
pub fn set_enabled_group(conn: &mut Connection, group_id: Option<&str>) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    let old: Option<String> = tx
        .query_row("SELECT id FROM word_groups WHERE enabled=1", [], |r| {
            r.get(0)
        })
        .optional()?;
    if old.as_deref() != group_id {
        close_pending_quizzes(&tx)?;
        crate::learning_store::reset_observation(&tx)?;
    }
    tx.execute("UPDATE word_groups SET enabled=0 WHERE enabled=1", [])?;
    if let Some(id) = group_id {
        let changed = tx.execute(
            "UPDATE word_groups SET enabled=1 WHERE id=? AND file_missing=0",
            [id],
        )?;
        if changed == 0 {
            return Err(rusqlite::Error::QueryReturnedNoRows);
        }
    }
    tx.commit()?;
    Ok(())
}

/// 测试核对整本词的实际状态。
#[cfg(test)]
pub fn enabled_group_words(conn: &Connection) -> rusqlite::Result<Vec<WordItem>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {WORD_COLUMNS} FROM learning_words WHERE archived_at IS NULL AND group_id IN
        (SELECT id FROM word_groups WHERE enabled=1 AND file_missing=0) ORDER BY id"
    ))?;
    let rows = stmt.query_map([], row_to_word_item)?.collect();
    rows
}

/// 常规复习不足时补充已学词，避免较大的词本前 80 个全为未学时无法加练。
pub fn planned_words(conn: &Connection, group: &str) -> rusqlite::Result<Vec<WordItem>> {
    let now = chrono::Utc::now().timestamp_millis();
    let mut stmt = conn.prepare(&format!(
        "SELECT {WORD_COLUMNS} FROM learning_words WHERE group_id=? AND archived_at IS NULL
         ORDER BY CASE WHEN COALESCE(next_review_at,0)>? THEN 1 ELSE 0 END,
         CASE mastery WHEN 'forgotten' THEN 0 WHEN 'shaky' THEN 1 WHEN 'mastered' THEN 2 ELSE 3 END,
         COALESCE(next_review_at,0),COALESCE(last_reviewed_at,0),id LIMIT 80"
    ))?;
    let mut result = stmt
        .query_map(params![group, now], row_to_word_item)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if result.len() == 80 && result.iter().all(|w| w.mastery == "unlearned") {
        let mut more = conn.prepare(&format!(
            "SELECT {WORD_COLUMNS} FROM learning_words WHERE group_id=? AND archived_at IS NULL
             AND mastery<>'unlearned' ORDER BY next_review_at,id LIMIT 10"
        ))?;
        result.extend(
            more.query_map([group], row_to_word_item)?
                .collect::<rusqlite::Result<Vec<_>>>()?,
        );
    }
    Ok(result)
}

/// 只有真实作答才能改变正误次数。每次作答结束自评覆盖，并更新下一次建议复习时间。
pub fn record_quiz_result(conn: &Connection, word_id: i64, correct: bool) -> rusqlite::Result<()> {
    let now = chrono::Utc::now().timestamp_millis();
    let item = word_by_id(conn, word_id)?;
    if item.archived_at.is_some() {
        return Err(rusqlite::Error::QueryReturnedNoRows);
    }
    let streak = if !correct {
        0
    } else if item.mastery_override.is_some() {
        1
    } else {
        item.streak.saturating_add(1)
    };
    let next = crate::learning_store::next_review(now, streak);
    conn.execute(
        "UPDATE words SET correct_count=correct_count+?, wrong_count=wrong_count+?,
            streak=?, last_outcome=?, last_reviewed_at=?, first_studied_at=COALESCE(first_studied_at,?), mastery_override=NULL,
            next_review_at=?, revision=revision+1 WHERE id=?",
        params![correct as i32,!correct as i32,streak,
            if correct { "correct" } else { "wrong" },now,now,next,word_id],
    )?;
    Ok(())
}

fn row_to_quiz_record(r: &rusqlite::Row) -> rusqlite::Result<QuizRecord> {
    let options_json: String = r.get(5)?;
    Ok(QuizRecord {
        id: r.get(0)?,
        word_id: r.get(1)?,
        group_id: r.get(2)?,
        quiz_type: r.get(3)?,
        question: r.get(4)?,
        options: serde_json::from_str(&options_json).unwrap_or_default(),
        correct_index: r.get(6)?,
        selected_index: r.get(7)?,
        is_correct: r.get::<_, Option<i32>>(8)?.map(|v| v != 0),
        source: r.get(9)?,
        created_at: r.get(10)?,
        answered_at: r.get(11)?,
        word: r.get(12)?,
        kana: r.get(13)?,
        meaning: r.get(14)?,
    })
}

const QUIZ_COLUMNS: &str = "id, word_id, group_id, quiz_type, question, options_json, correct_index, selected_index, is_correct, source, created_at, answered_at,word_snapshot,kana_snapshot,meaning_snapshot";
const QUIZ_SELECT: &str = "SELECT q.id,q.word_id,q.group_id,q.quiz_type,q.question,q.options_json,q.correct_index,q.selected_index,q.is_correct,q.source,q.created_at,q.answered_at,q.word_snapshot,q.kana_snapshot,q.meaning_snapshot FROM quiz_records q";

/// 出题和目标词快照一并落库。答题时仍校验当前组和有效期。
pub fn insert_quiz_record(conn: &Connection, record: &QuizRecord) -> rusqlite::Result<()> {
    let options_json = serde_json::to_string(&record.options).unwrap_or_default();
    conn.execute(
        &format!("INSERT INTO quiz_records({QUIZ_COLUMNS}) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"),
        params![
            record.id,
            record.word_id,
            record.group_id,
            record.quiz_type,
            record.question,
            options_json,
            record.correct_index,
            record.selected_index,
            record.is_correct.map(|v| v as i32),
            record.source,
            record.created_at,
            record.answered_at,
            record.word,
            record.kana,
            record.meaning
        ],
    )?;
    Ok(())
}

fn quiz_record_by_id(conn: &Connection, quiz_id: &str) -> rusqlite::Result<Option<QuizRecord>> {
    conn.query_row(
        &format!("{QUIZ_SELECT} WHERE q.id=?"),
        [quiz_id],
        row_to_quiz_record,
    )
    .optional()
}

pub fn close_pending_quizzes(conn: &Connection) -> rusqlite::Result<usize> {
    conn.execute(
        "UPDATE quiz_records SET closed=1 WHERE selected_index IS NULL AND closed=0",
        [],
    )
}

pub fn dismiss_quiz(conn: &Connection, id: &str) -> rusqlite::Result<usize> {
    conn.execute(
        "UPDATE quiz_records SET closed=1 WHERE selected_index IS NULL AND id=?",
        [id],
    )
}

pub fn quiz_word_is_current(conn: &Connection, record: &QuizRecord) -> rusqlite::Result<bool> {
    conn.query_row("SELECT EXISTS(SELECT 1 FROM words w JOIN word_groups g ON g.id=w.group_id
        WHERE g.enabled=1 AND g.file_missing=0 AND w.archived_at IS NULL AND w.id=? AND w.group_id=? AND w.word=? AND w.kana=? AND w.meaning=?)",
        params![record.word_id,record.group_id,record.word,record.kana,record.meaning],|r|r.get(0))
}

fn first_valid_timestamp(now: i64, ttl_seconds: i64, started_at: i64) -> i64 {
    now.saturating_sub(ttl_seconds.clamp(1, 3600) * 1000)
        .saturating_add(1)
        .max(started_at)
}

/// 作答落库：事务内回填选择并联动单词统计；重复作答直接返回已落库结果，题目不存在返回 None。
pub fn answer_quiz_record(
    conn: &mut Connection,
    quiz_id: &str,
    selected_index: i64,
    now: i64,
    started_at: i64,
) -> rusqlite::Result<Option<QuizAnswerResult>> {
    let tx = conn.transaction()?;
    let Some(mut record) = quiz_record_by_id(&tx, quiz_id)? else {
        return Ok(None);
    };
    if record.selected_index.is_some() {
        return Ok(Some(QuizAnswerResult {
            record,
            already_answered: true,
        }));
    }
    let (enabled, ttl): (bool, i64) = tx.query_row(
        "SELECT study_enabled,study_quiz_ttl_seconds FROM app_settings WHERE id=1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if !enabled
        || record.created_at < first_valid_timestamp(now, ttl, started_at)
        || record.created_at > now
        || record.options.len() != 3
        || !(0..3).contains(&selected_index)
        || !(0..3).contains(&record.correct_index)
        || tx.query_row(
            "SELECT closed FROM quiz_records WHERE id=?",
            [quiz_id],
            |r| r.get::<_, bool>(0),
        )?
        || !quiz_word_is_current(&tx, &record)?
    {
        return Ok(None);
    }
    let is_correct = selected_index == record.correct_index;
    tx.execute(
        "UPDATE quiz_records SET selected_index=?, is_correct=?, answered_at=? WHERE id=?",
        params![selected_index, is_correct as i32, now, quiz_id],
    )?;
    record_quiz_result(&tx, record.word_id, is_correct)?;
    record.selected_index = Some(selected_index);
    record.is_correct = Some(is_correct);
    record.answered_at = Some(now);
    tx.commit()?;
    Ok(Some(QuizAnswerResult {
        record,
        already_answered: false,
    }))
}

/// 是否存在未作答且仍在答题有效期内的选择题。
/// 有效期 = 答题气泡显示时间（study_quiz_ttl_seconds）：气泡消失即视为放弃，不再阻塞后续出题
///（历史页仍显示为「未作答」）。应用启动前出的旧题一律视为已过期。
pub fn has_pending_quiz(
    conn: &Connection,
    now: i64,
    ttl_seconds: i64,
    app_started_at: i64,
) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM quiz_records WHERE selected_index IS NULL AND closed=0 AND created_at BETWEEN ? AND ?)",
        params![first_valid_timestamp(now,ttl_seconds,app_started_at),now],|r|r.get(0),
    )
}

/// 最近一次出题时间（持续模式限流用；无记录返回 None）。
pub fn latest_quiz_created_at(conn: &Connection) -> rusqlite::Result<Option<i64>> {
    conn.query_row("SELECT MAX(created_at) FROM quiz_records", [], |r| r.get(0))
}

/// 没有可用词条时不声明全部掌握。
pub fn enabled_group_all_mastered(conn: &Connection) -> rusqlite::Result<bool> {
    Ok(enabled_group(conn)?.is_some_and(|g| g.word_count > 0 && g.mastered == g.word_count))
}

/// 学习历史页的完整题目记录（含正确选项与用户选择），按时间倒序。
pub fn list_quiz_records(conn: &Connection, limit: u32) -> rusqlite::Result<Vec<QuizRecord>> {
    let mut stmt = conn.prepare(&format!(
        "{QUIZ_SELECT} ORDER BY q.created_at DESC,q.rowid DESC LIMIT ?"
    ))?;
    let rows = stmt
        .query_map([limit.min(500)], row_to_quiz_record)?
        .collect();
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open;
    fn activate(conn: &mut Connection) {
        set_enabled_group(conn, Some("N5")).unwrap();
        conn.execute("UPDATE app_settings SET study_enabled=1", [])
            .unwrap();
    }
    /// 测试辅助：导入一个三词小组。
    fn seed_group(conn: &mut Connection, name: &str) -> Vec<WordItem> {
        upsert_word_group(
            conn,
            name,
            &format!("{name}.xlsx"),
            &[
                ("食べる".into(), "たべる".into(), "吃".into()),
                ("飲む".into(), "のむ".into(), "喝".into()),
                ("行く".into(), "いく".into(), "去".into()),
            ],
        )
        .unwrap();
        list_words(conn, name).unwrap()
    }

    #[test]
    fn word_group_reimport_preserves_stats_and_merges() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = open(&dir.path().join("test.db")).unwrap();
        let words = seed_group(&mut conn, "N5-动词");
        // 制造学习记录：食べる 答对两次（已掌握），飲む 答错一次（不记得）。
        record_quiz_result(&conn, words[0].id, true).unwrap();
        record_quiz_result(&conn, words[0].id, true).unwrap();
        record_quiz_result(&conn, words[1].id, false).unwrap();
        let mastered_id = words[0].id;
        // 重导入：食べる 意思改了、行く 被文件删除、新增 見る。
        upsert_word_group(
            &conn,
            "N5-动词",
            "N5-动词.xlsx",
            &[
                ("食べる".into(), "たべる".into(), "吃；进食".into()),
                ("飲む".into(), "のむ".into(), "喝".into()),
                ("見る".into(), "みる".into(), "看".into()),
            ],
        )
        .unwrap();
        let merged = list_words(&conn, "N5-动词").unwrap();
        assert_eq!(merged.len(), 3);
        let taberu = merged.iter().find(|w| w.word == "食べる").unwrap();
        // id 稳定、统计保留、意思更新。
        assert_eq!(taberu.id, mastered_id);
        assert_eq!(taberu.mastery, "mastered");
        assert_eq!(taberu.meaning, "吃；进食");
        assert_eq!(
            merged.iter().find(|w| w.word == "飲む").unwrap().mastery,
            "forgotten"
        );
        // 删除的词没了，新词进来了。
        assert!(merged.iter().all(|w| w.word != "行く"));
        assert_eq!(
            merged.iter().find(|w| w.word == "見る").unwrap().mastery,
            "unlearned"
        );
    }

    #[test]
    fn xlsx_disappearance_preserves_reviews_and_never_undoes_an_explicit_archive() {
        let mut conn = open(std::path::Path::new(":memory:")).unwrap();
        let words = seed_group(&mut conn, "base");
        record_quiz_result(&conn, words[0].id, true).unwrap();
        let tx = conn.transaction().unwrap();
        crate::learning_store::apply(
            &tx,
            "base",
            &crate::learning_store::Edit::Archive { id: words[1].id },
            Some(words[1].revision),
            crate::learning_store::Writer {
                source: "manual",
                run_id: None,
            },
        )
        .unwrap();
        tx.commit().unwrap();
        upsert_word_group(&conn, "base", "base.xlsx", &[]).unwrap();
        assert!(list_words(&conn, "base").unwrap().is_empty());
        assert_eq!(archived_words(&conn).unwrap().len(), 3);
        let restored = seed_group(&mut conn, "base");
        assert_eq!(restored.len(), 2);
        assert_eq!(restored[0].id, words[0].id);
        assert_eq!(restored[0].correct_count, 1);
        assert_eq!(archived_words(&conn).unwrap()[0].id, words[1].id);
    }

    #[test]
    fn word_group_reimport_keeps_enabled_flag() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = open(&dir.path().join("test.db")).unwrap();
        seed_group(&mut conn, "N5-动词");
        set_enabled_group(&mut conn, Some("N5-动词")).unwrap();
        // 重导入（模拟文件内容变化）：词条替换但启用状态保留。
        upsert_word_group(
            &conn,
            "N5-动词",
            "N5-动词.xlsx",
            &[("見る".into(), "みる".into(), "看".into())],
        )
        .unwrap();
        let groups = list_word_groups(&conn).unwrap();
        assert_eq!(groups.len(), 1);
        assert!(groups[0].enabled);
        assert_eq!(groups[0].word_count, 1);
        assert_eq!(groups[0].unlearned, 1);
        let words = list_words(&conn, "N5-动词").unwrap();
        assert_eq!(words.len(), 1);
        assert_eq!(words[0].word, "見る");
    }

    #[test]
    fn enabled_group_is_exclusive() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = open(&dir.path().join("test.db")).unwrap();
        seed_group(&mut conn, "A组");
        seed_group(&mut conn, "B组");
        set_enabled_group(&mut conn, Some("A组")).unwrap();
        set_enabled_group(&mut conn, Some("B组")).unwrap();
        let groups = list_word_groups(&conn).unwrap();
        assert_eq!(groups.iter().filter(|g| g.enabled).count(), 1);
        assert!(groups.iter().find(|g| g.id == "B组").unwrap().enabled);
        // 取消启用。
        set_enabled_group(&mut conn, None).unwrap();
        assert!(enabled_group_words(&conn).unwrap().is_empty());
        // 不存在的组报错。
        assert!(set_enabled_group(&mut conn, Some("不存在")).is_err());
    }

    #[test]
    fn quiz_result_updates_word_stats_and_mastery() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = open(&dir.path().join("test.db")).unwrap();
        let words = seed_group(&mut conn, "N5");
        let word_id = words[0].id;
        assert_eq!(list_words(&conn, "N5").unwrap()[0].mastery, "unlearned");
        record_quiz_result(&conn, word_id, true).unwrap();
        assert_eq!(list_words(&conn, "N5").unwrap()[0].mastery, "shaky");
        record_quiz_result(&conn, word_id, true).unwrap();
        // streak>=2 → 已掌握
        assert_eq!(list_words(&conn, "N5").unwrap()[0].mastery, "mastered");
        record_quiz_result(&conn, word_id, false).unwrap();
        // 最近一次答错 → 不记得
        let word = &list_words(&conn, "N5").unwrap()[0];
        assert_eq!(word.mastery, "forgotten");
        assert_eq!(word.streak, 0);
        assert_eq!(word.correct_count, 2);
        assert_eq!(word.wrong_count, 1);
        assert!(word.last_reviewed_at.is_some());
        // 组级掌握度计数联动。
        let group = &list_word_groups(&conn).unwrap()[0];
        assert_eq!(group.forgotten, 1);
        assert_eq!(group.unlearned, 2);
    }

    #[test]
    fn pending_quiz_respects_ttl_and_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = open(&dir.path().join("test.db")).unwrap();
        let words = seed_group(&mut conn, "N5");
        activate(&mut conn);
        let now = 1_000_000_000i64;
        let mut record = QuizRecord {
            id: "q1".into(),
            word_id: words[0].id,
            group_id: "N5".into(),
            quiz_type: "meaning".into(),
            question: "q".into(),
            options: vec!["吃".into(), "喝".into(), "去".into()],
            correct_index: 0,
            selected_index: None,
            is_correct: None,
            source: "study_review".into(),
            created_at: now - 10_000, // 10 秒前，在 60 秒答题期内
            answered_at: None,
            word: words[0].word.clone(),
            kana: words[0].kana.clone(),
            meaning: words[0].meaning.clone(),
        };
        insert_quiz_record(&conn, &record).unwrap();
        // 有效期内、启动之后 → 算未答。
        assert!(has_pending_quiz(&conn, now, 60, 0).unwrap());
        // 超过答题气泡时间 → 视为放弃。
        assert!(!has_pending_quiz(&conn, now, 5, 0).unwrap());
        // 应用重启（启动时间晚于出题时间）→ 旧题一律过期。
        assert!(!has_pending_quiz(&conn, now, 60, now - 5_000).unwrap());
        for (index, time, start) in [
            (-1, now, 0),
            (3, now, 0),
            (1, now + 50_000, 0),
            (0, now, now - 5_000),
        ] {
            assert!(answer_quiz_record(&mut conn, "q1", index, time, start)
                .unwrap()
                .is_none());
        }
        assert_eq!(list_words(&conn, "N5").unwrap()[0].wrong_count, 0);
        assert!(has_pending_quiz(&conn, now, 60, record.created_at).unwrap());
        // 已作答的题不算未答：答掉两题后无未答题。
        record.created_at = now - 1_000;
        record.id = "q2".into();
        insert_quiz_record(&conn, &record).unwrap();
        answer_quiz_record(&mut conn, "q2", 0, now, 0).unwrap();
        dismiss_quiz(&conn, "q1").unwrap();
        assert!(answer_quiz_record(&mut conn, "q1", 0, now, 0)
            .unwrap()
            .is_none());
        assert!(!has_pending_quiz(&conn, now, 60, 0).unwrap());
    }

    #[test]
    fn quiz_record_insert_answer_and_reanswer() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = open(&dir.path().join("test.db")).unwrap();
        let words = seed_group(&mut conn, "N5");
        activate(&mut conn);
        let record = QuizRecord {
            id: "q1".into(),
            word_id: words[0].id,
            group_id: "N5".into(),
            quiz_type: "meaning".into(),
            question: "「食べる」的中文意思是？".into(),
            options: vec!["吃".into(), "喝".into(), "去".into()],
            correct_index: 0,
            selected_index: None,
            is_correct: None,
            source: "study_review".into(),
            created_at: 1,
            answered_at: None,
            word: words[0].word.clone(),
            kana: words[0].kana.clone(),
            meaning: words[0].meaning.clone(),
        };
        insert_quiz_record(&conn, &record).unwrap();
        assert!(has_pending_quiz(&conn, 2, 60, 0).unwrap());
        // 答错。
        let result = answer_quiz_record(&mut conn, "q1", 1, 2, 0)
            .unwrap()
            .unwrap();
        assert!(!result.already_answered);
        assert_eq!(result.record.is_correct, Some(false));
        assert!(!has_pending_quiz(&conn, 2, 60, 0).unwrap());
        // 单词统计已联动。
        assert_eq!(list_words(&conn, "N5").unwrap()[0].mastery, "forgotten");
        // 重复作答：返回已有结果，不再改统计。
        let again = answer_quiz_record(&mut conn, "q1", 0, 2, 0)
            .unwrap()
            .unwrap();
        assert!(again.already_answered);
        assert_eq!(again.record.selected_index, Some(1));
        assert_eq!(list_words(&conn, "N5").unwrap()[0].wrong_count, 1);
        // 不存在的题。
        assert!(answer_quiz_record(&mut conn, "不存在", 0, 2, 0)
            .unwrap()
            .is_none());
        // 保留出题时的目标词本体。
        let records = list_quiz_records(&conn, 10).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].word, "食べる");
        assert_eq!(records[0].kana, "たべる");
        assert_eq!(records[0].meaning, "吃");
        // 重导入删掉旧词后，历史题目仍能回顾当时的词条。
        upsert_word_group(
            &conn,
            "N5",
            "N5.xlsx",
            &[("見る".into(), "みる".into(), "看".into())],
        )
        .unwrap();
        let records = list_quiz_records(&conn, 10).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].word, "食べる");
        assert_eq!(records[0].kana, "たべる");
        assert_eq!(records[0].meaning, "吃");
        // 已答记录仍可回显。
        assert_eq!(records[0].selected_index, Some(1));
    }
}
