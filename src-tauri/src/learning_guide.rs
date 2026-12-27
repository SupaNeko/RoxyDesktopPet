//! 学习建议与长期偏好分开。建议只能调整候选顺序，无法伪造作答、抬高额度或启用题型。
use crate::{
    db,
    learning_store::{self, DAY},
};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub observation: String,
    pub next_step: String,
    pub focus: String,
    #[serde(default)]
    pub word_ids: Vec<i64>,
}

#[derive(Debug, Serialize)]
pub struct Guide {
    pub id: i64,
    pub run_id: i64,
    pub created_at: i64,
    pub observation: String,
    pub next_step: String,
    pub focus: String,
    #[serde(skip)]
    pub word_ids: Vec<i64>,
}

/// 撤回也算修订。并发旧任务不得重新放回刚刚撤回的建议。
pub fn version(conn: &Connection, group: &str, session: &str) -> rusqlite::Result<i64> {
    Ok(conn.query_row("SELECT CASE WHEN dismissed=1 THEN -id ELSE id END FROM study_guides WHERE group_id=? AND session=? ORDER BY id DESC LIMIT 1",
        [group,session],|r|r.get(0)).optional()?.unwrap_or_default())
}

pub fn current(
    conn: &Connection,
    group: &str,
    session: &str,
    profile_revision: i64,
) -> rusqlite::Result<Option<Guide>> {
    let now = chrono::Utc::now().timestamp_millis();
    let id = version(conn, group, session)?;
    if id <= 0 {
        return Ok(None);
    }
    // 只考虑最新版本。撤回或过期时，早期结论不会再次出现。
    conn.query_row("SELECT id,run_id,created_at,observation,next_step,focus,priority_json FROM study_guides s
        WHERE id=? AND profile_revision=? AND created_at BETWEEN ? AND ?
        AND (SELECT COUNT(*) FROM quiz_records q WHERE q.group_id=s.group_id AND q.rowid>s.answer_through
        AND q.answered_at IS NOT NULL)<24",
        params![id,profile_revision,now-7*DAY,now],
        |r|Ok(Guide{id:r.get(0)?,run_id:r.get(1)?,created_at:r.get(2)?,observation:r.get(3)?,next_step:r.get(4)?,
           focus:r.get(5)?,word_ids:serde_json::from_str(&r.get::<_,String>(6)?).unwrap_or_default()})).optional()
}

pub fn dismiss(conn: &Connection, id: i64) -> rusqlite::Result<bool> {
    let n = conn.execute(
        "UPDATE study_guides AS g SET dismissed=1 WHERE id=? AND dismissed=0 AND id=(
        SELECT MAX(id) FROM study_guides WHERE group_id=g.group_id AND session=g.session)",
        [id],
    )?;
    Ok(n == 1)
}

pub fn save(
    tx: &Transaction<'_>,
    group: &str,
    session: &str,
    expected: i64,
    run: i64,
    draft: &Draft,
    words: &[db::WordItem],
) -> Result<String, String> {
    if version(tx, group, session).map_err(|e| e.to_string())? != expected {
        return Err("学习建议已变化".into());
    }
    for field in [&draft.observation, &draft.next_step] {
        if field.trim().is_empty()
            || field.chars().count() > 180
            || field.chars().any(char::is_control)
            || crate::memory_store::sensitive(field)
            || crate::intent::is_system_question(field)
        {
            return Err("学习建议应为简短的教学说明".into());
        }
    }
    if !matches!(
        draft.focus.as_str(),
        "balanced" | "reading" | "meaning" | "spelling"
    ) || draft.word_ids.len() > 5
    {
        return Err("建议的练习重点无效".into());
    }
    let mut ids = Vec::new();
    for &id in &draft.word_ids {
        if ids.contains(&id) || !words.iter().any(|w| w.id == id && w.group_id == group) {
            return Err("建议针对了重复或未知词条".into());
        }
        let word = db::word_by_id(tx, id).map_err(|_| "建议中的词条已变化")?;
        if word.archived_at.is_some() || word.group_id != group {
            return Err("建议中的词条已变化".into());
        }
        ids.push(id);
    }
    let json = serde_json::to_string(&ids).map_err(|_| "无法保存学习建议")?;
    let profile = learning_store::profile(tx).map_err(|e| e.to_string())?;
    tx.execute("INSERT INTO study_guides(group_id,session,run_id,created_at,profile_revision,answer_through,
      observation,next_step,focus,priority_json) VALUES(?1,?2,?3,?4,?5,
      (SELECT COALESCE(MAX(rowid),0) FROM quiz_records WHERE group_id=?1 AND answered_at IS NOT NULL),?6,?7,?8,?9)",
      params![group,session,run,chrono::Utc::now().timestamp_millis(),profile.revision,
              draft.observation.trim(),draft.next_step.trim(),draft.focus,json]).map_err(|e|e.to_string())?;
    Ok(format!(
        "{} {}",
        draft.observation.trim(),
        draft.next_step.trim()
    ))
}
