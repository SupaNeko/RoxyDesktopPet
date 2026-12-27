//! 日语学习档案、词条版本和可撤销的整理记录。所有写操作由上层在同一事务内调用。
use crate::{db, db::WordItem};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

pub const STARTER: &str = ":roxy-japanese";
pub const DAY: i64 = 86_400_000;

/// 单独的内置词本不依赖文件系统。已有选组保持不变，重启不覆盖用户对内置内容的修改。
pub fn install(conn: &mut Connection) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    let created = tx.execute(
        "INSERT OR IGNORE INTO word_groups(id,name,file_name,enabled,imported_at)
         VALUES(?,'日常日语 · 入门','',NOT EXISTS(SELECT 1 FROM word_groups WHERE enabled=1),?)",
        params![STARTER, chrono::Utc::now().timestamp_millis()],
    )?;
    if created > 0 {
        let mut insert = tx.prepare(
            "INSERT INTO words(group_id,word,kana,meaning,example,example_zh,origin)
             VALUES(?,?,?,?,?,?,'builtin')",
        )?;
        for row in include_str!("japanese.tsv").lines() {
            let fields: Vec<_> = row.split('\t').collect();
            let [word, kana, meaning, example, translation] = &fields[..] else {
                return Err(rusqlite::Error::InvalidQuery);
            };
            insert.execute(params![STARTER, word, kana, meaning, example, translation])?;
        }
        recount(&tx, STARTER)?;
    }
    tx.commit()
}

fn recount(conn: &Connection, group: &str) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE word_groups SET word_count=(SELECT COUNT(*) FROM words
        WHERE group_id=?1 AND archived_at IS NULL) WHERE id=?1",
        [group],
    )?;
    Ok(())
}

/// 不是测试分数。答错后稍等再练，连对后依次延长间隔，上限一个月。
pub fn next_review(now: i64, streak: i64) -> i64 {
    now.saturating_add(match streak {
        ..=0 => 10 * 60_000,
        1 => DAY,
        2 => 3 * DAY,
        3 => 7 * DAY,
        4 => 14 * DAY,
        _ => 30 * DAY,
    })
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Profile {
    pub focus: String,
    pub pace: String,
    pub daily_new: i64,
    pub interests: String,
    pub notes: String,
    pub auto_organize: bool,
    pub revision: i64,
    pub updated_at: i64,
}

pub fn profile(conn: &Connection) -> rusqlite::Result<Profile> {
    conn.query_row(
        "SELECT focus,pace,daily_new,interests,notes,auto_organize,revision,updated_at
         FROM learning_profile WHERE id=1",
        [],
        |r| {
            Ok(Profile {
                focus: r.get(0)?,
                pace: r.get(1)?,
                daily_new: r.get(2)?,
                interests: r.get(3)?,
                notes: r.get(4)?,
                auto_organize: r.get(5)?,
                revision: r.get(6)?,
                updated_at: r.get(7)?,
            })
        },
    )
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    Add {
        word: String,
        kana: String,
        meaning: String,
        #[serde(default)]
        example: String,
        #[serde(default)]
        example_zh: String,
    },
    #[serde(rename = "edit")]
    Update {
        id: i64,
        meaning: Option<String>,
        example: Option<String>,
        example_zh: Option<String>,
    },
    Archive {
        id: i64,
    },
    Restore {
        id: i64,
    },
    Mark {
        id: i64,
        mastery: String,
    },
    Preferences {
        focus: Option<String>,
        pace: Option<String>,
        daily_new: Option<i64>,
        interests: Option<String>,
        notes: Option<String>,
        auto_organize: Option<bool>,
    },
}

impl Edit {
    pub fn word_id(&self) -> Option<i64> {
        match self {
            Self::Add { .. } | Self::Preferences { .. } => None,
            Self::Update { id, .. }
            | Self::Archive { id }
            | Self::Restore { id }
            | Self::Mark { id, .. } => Some(*id),
        }
    }
    pub fn action(&self) -> &'static str {
        match self {
            Self::Add { .. } => "add",
            Self::Update { .. } => "edit",
            Self::Archive { .. } => "archive",
            Self::Restore { .. } => "restore",
            Self::Mark { .. } => "mark",
            Self::Preferences { .. } => "preferences",
        }
    }
}

#[derive(Clone, Copy)]
pub struct Writer<'a> {
    pub source: &'a str,
    pub run_id: Option<i64>,
}

pub const MANUAL: Writer<'static> = Writer {
    source: "manual",
    run_id: None,
};

fn checked(text: &str, max: usize, blank: bool) -> Result<&str, String> {
    let text = text.trim();
    if (!blank && text.is_empty())
        || text.chars().count() > max
        || text.chars().any(char::is_control)
    {
        return Err(format!("学习内容格式无效，单项请限制在 {max} 字内"));
    }
    if crate::memory_store::sensitive(text) {
        return Err("学习资料中请勿包含密码或密钥".into());
    }
    Ok(text)
}

fn validate_word(item: &WordItem) -> Result<(), String> {
    checked(&item.meaning, 160, false)?;
    checked(&item.example, 240, true)?;
    checked(&item.example_zh, 240, true)?;
    if item.example.is_empty() != item.example_zh.is_empty() {
        return Err("例句和中文翻译需要一起填写".into());
    }
    Ok(())
}

fn sql(error: rusqlite::Error) -> String {
    error.to_string()
}

fn encode(value: &impl Serialize) -> Result<String, String> {
    serde_json::to_string(value).map_err(|_| "无法保存学习版本".into())
}

fn expect_revision(actual: i64, expected: Option<i64>) -> Result<(), String> {
    if expected != Some(actual) {
        return Err("学习内容已变化，请刷新后再试".into());
    }
    Ok(())
}

struct Change<'a> {
    id: Option<i64>,
    action: &'a str,
    label: &'a str,
    before: Option<String>,
    after: String,
    revision: i64,
}

fn record(conn: &Connection, writer: Writer<'_>, change: Change<'_>) -> Result<(), String> {
    conn.execute(
        "INSERT INTO study_changes(word_id,action,label,source,run_id,before_json,after_json,revision,created_at)
        VALUES(?,?,?,?,?,?,?,?,?)",
        params![change.id,change.action,change.label,writer.source,writer.run_id,change.before,
            change.after,change.revision,chrono::Utc::now().timestamp_millis()]
    ).map_err(sql)?;
    Ok(())
}

fn save_profile(
    conn: &Connection,
    old: &Profile,
    new: &Profile,
    writer: Writer<'_>,
) -> Result<Option<String>, String> {
    if old == new {
        return Ok(None);
    }
    if !matches!(
        new.focus.as_str(),
        "balanced" | "reading" | "meaning" | "spelling"
    ) || !matches!(new.pace.as_str(), "gentle" | "normal" | "intensive")
        || !(0..=30).contains(&new.daily_new)
    {
        return Err("学习偏好无效，每日新词请设为 0 至 30 个".into());
    }
    checked(&new.interests, 120, true)?;
    checked(&new.notes, 320, true)?;
    if old.auto_organize != new.auto_organize {
        reset_observation(conn).map_err(sql)?;
    }
    let changed = conn
        .execute(
            "UPDATE learning_profile SET focus=?,pace=?,daily_new=?,interests=?,notes=?,
        auto_organize=?,revision=revision+1,updated_at=? WHERE id=1 AND revision=?",
            params![
                new.focus,
                new.pace,
                new.daily_new,
                new.interests,
                new.notes,
                new.auto_organize,
                chrono::Utc::now().timestamp_millis(),
                old.revision
            ],
        )
        .map_err(sql)?;
    if changed != 1 {
        return Err("学习偏好已有新版本".into());
    }
    if new.pace != old.pace {
        db::reset_study_schedule(
            conn,
            &db::get_settings(conn).map_err(sql)?,
            chrono::Utc::now().timestamp_millis(),
        )
        .map_err(sql)?;
    }
    let saved = profile(conn).map_err(sql)?;
    record(
        conn,
        writer,
        Change {
            id: None,
            action: "preferences",
            label: "学习偏好",
            before: Some(encode(old)?),
            after: encode(&saved)?,
            revision: saved.revision,
        },
    )?;
    Ok(Some("已更新学习偏好".into()))
}

pub fn reset_observation(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute("UPDATE learning_profile SET last_message_rowid=COALESCE((SELECT MAX(rowid) FROM messages),0),
        last_quiz_rowid=COALESCE((SELECT MAX(rowid) FROM quiz_records),0),last_auto_at=0,generation=generation+1 WHERE id=1",[])?;
    Ok(())
}

fn insert_word(
    conn: &Connection,
    group: &str,
    item: &WordItem,
    writer: Writer<'_>,
) -> Result<Option<String>, String> {
    checked(&item.word, 80, false)?;
    checked(&item.kana, 100, false)?;
    if !item
        .kana
        .chars()
        .all(|c| matches!(c,'ぁ'..='ゖ'|'ァ'..='ヺ'|'ー'|'・'|' '|'　'))
    {
        return Err("读音请使用日语假名".into());
    }
    validate_word(item)?;
    let available: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM word_groups WHERE id=? AND file_missing=0)",
            [group],
            |r| r.get(0),
        )
        .map_err(sql)?;
    if !available {
        return Err("请先选择可用的日语词本".into());
    }
    let inserted=conn.execute(
        "INSERT INTO words(group_id,word,kana,meaning,example,example_zh,origin,customized,revision)
        VALUES(?,?,?,?,?,?,'local',1,1) ON CONFLICT(group_id,word,kana) DO NOTHING",
        params![group,item.word,item.kana,item.meaning,item.example,item.example_zh],
    ).map_err(sql)?;
    // 重复的添加请求不能覆盖已有释义，也不能使回收站的词复活。
    if inserted == 0 {
        return Ok(None);
    }
    let saved = db::word_by_id(conn, conn.last_insert_rowid()).map_err(sql)?;
    recount(conn, group).map_err(sql)?;
    record(
        conn,
        writer,
        Change {
            id: Some(saved.id),
            action: "add",
            label: &saved.word,
            before: None,
            after: encode(&saved)?,
            revision: saved.revision,
        },
    )?;
    Ok(Some(format!(
        "新增「{}」（{}）{}",
        saved.word, saved.kana, saved.meaning
    )))
}

fn save_word(
    conn: &Connection,
    previous: &WordItem,
    current: &WordItem,
    action: &str,
    writer: Writer<'_>,
) -> Result<Option<String>, String> {
    if current.meaning == previous.meaning
        && current.example == previous.example
        && current.example_zh == previous.example_zh
        && current.archived_at == previous.archived_at
        && current.mastery_override == previous.mastery_override
    {
        return Ok(None);
    }
    let changed = conn
        .execute(
            "UPDATE words SET meaning=?,example=?,example_zh=?,archived_at=?,mastery_override=?,
            next_review_at=?,customized=?,revision=revision+1 WHERE id=? AND revision=?",
            params![
                current.meaning,
                current.example,
                current.example_zh,
                current.archived_at,
                current.mastery_override,
                current.next_review_at,
                current.customized,
                current.id,
                previous.revision
            ],
        )
        .map_err(sql)?;
    if changed != 1 {
        return Err("词条已被修改".into());
    }
    if current.archived_at != previous.archived_at {
        recount(conn, &current.group_id).map_err(sql)?;
    }
    if current.archived_at.is_some() || current.meaning != previous.meaning || action == "mark" {
        conn.execute("UPDATE quiz_records SET closed=1 WHERE word_id=? AND selected_index IS NULL AND closed=0",
            [current.id]).map_err(sql)?;
    }
    let saved = db::word_by_id(conn, current.id).map_err(sql)?;
    record(
        conn,
        writer,
        Change {
            id: Some(current.id),
            action,
            label: &current.word,
            before: Some(encode(previous)?),
            after: encode(&saved)?,
            revision: saved.revision,
        },
    )?;
    let name = &current.word;
    Ok(Some(match action {
        "archive" => format!("「{name}」已移到回收站"),
        "restore" => format!("已恢复「{name}」"),
        "undo" => format!("已撤销「{name}」的上次变更"),
        "mark" => format!("「{name}」标为{}", crate::study::mastery_label(&saved)),
        _ => format!("已更新「{name}」"),
    }))
}

/// 词条 ID、原版本与目标组同时校验。后台生成期间的答题、手改或重新导入优先。
pub fn apply(
    conn: &rusqlite::Transaction<'_>,
    group: &str,
    edit: &Edit,
    revision: Option<i64>,
    writer: Writer<'_>,
) -> Result<Option<String>, String> {
    match edit {
        Edit::Add {
            word,
            kana,
            meaning,
            example,
            example_zh,
        } => {
            let item = WordItem {
                word: word.trim().into(),
                kana: kana.trim().into(),
                meaning: meaning.trim().into(),
                example: example.trim().into(),
                example_zh: example_zh.trim().into(),
                ..Default::default()
            };
            insert_word(conn, group, &item, writer)
        }
        Edit::Preferences {
            focus,
            pace,
            daily_new,
            interests,
            notes,
            auto_organize,
        } => {
            let old = profile(conn).map_err(sql)?;
            expect_revision(old.revision, revision)?;
            if auto_organize.is_some() && writer.source != "manual" {
                return Err("自动整理开关只能由用户操作".into());
            }
            let mut new = old.clone();
            if let Some(value) = focus {
                new.focus = value.clone();
            }
            if let Some(value) = pace {
                new.pace = value.clone();
            }
            if let Some(value) = daily_new {
                new.daily_new = *value;
            }
            if let Some(value) = interests {
                new.interests = value.trim().into();
            }
            if let Some(value) = notes {
                new.notes = value.trim().into();
            }
            if let Some(value) = auto_organize {
                new.auto_organize = *value;
            }
            save_profile(conn, &old, &new, writer)
        }
        _ => {
            let id = edit.word_id().ok_or("缺少词条编号")?;
            let old = db::word_by_id(conn, id).map_err(|_| "找不到这个词条")?;
            expect_revision(old.revision, revision)?;
            if old.group_id != group {
                return Err("词条不在这个词本中".into());
            }
            if old.archived_at.is_some() != matches!(edit, Edit::Restore { .. }) {
                return Err("词条的移除状态已变化".into());
            }
            let mut new = old.clone();
            match edit {
                Edit::Update {
                    meaning,
                    example,
                    example_zh,
                    ..
                } => {
                    if let Some(value) = meaning {
                        new.meaning = value.trim().into();
                    }
                    if example.is_some() != example_zh.is_some() {
                        return Err("请同时提供日语例句和中文翻译".into());
                    }
                    if let (Some(jp), Some(zh)) = (example, example_zh) {
                        new.example = jp.trim().into();
                        new.example_zh = zh.trim().into();
                    }
                    validate_word(&new)?;
                    new.customized = true;
                }
                Edit::Archive { .. } => {
                    new.archived_at = Some(chrono::Utc::now().timestamp_millis())
                }
                Edit::Restore { .. } => {
                    new.archived_at = None;
                    new.customized = true;
                }
                Edit::Mark { mastery, .. } => {
                    let now = chrono::Utc::now().timestamp_millis();
                    new.next_review_at = match mastery.as_str() {
                        "mastered" => Some(next_review(now, 2)),
                        "shaky" => Some(next_review(now, 1)),
                        "forgotten" => Some(now),
                        "unlearned" => None,
                        _ => return Err("未知掌握度".into()),
                    };
                    new.mastery_override = Some(mastery.clone());
                }
                _ => unreachable!(),
            }
            save_word(conn, &old, &new, edit.action(), writer)
        }
    }
}

pub fn undo(tx: &rusqlite::Transaction<'_>, change_id: i64) -> Result<String, String> {
    let (id, before, revision): (Option<i64>, Option<String>, i64) = tx
        .query_row(
            "SELECT word_id,before_json,revision FROM study_changes WHERE id=?",
            [change_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|_| "未找到整理记录")?;
    let writer = Writer {
        source: "undo",
        run_id: None,
    };
    let changed = if let Some(id) = id {
        let current = db::word_by_id(tx, id).map_err(|_| "词条不存在")?;
        expect_revision(current.revision, Some(revision))?;
        let previous = if let Some(before) = before {
            serde_json::from_str::<WordItem>(&before).map_err(|_| "无法读取历史词条")?
        } else {
            let mut archived = current.clone();
            archived.archived_at = Some(chrono::Utc::now().timestamp_millis());
            archived
        };
        save_word(tx, &current, &previous, "undo", writer)?
    } else {
        let current = profile(tx).map_err(sql)?;
        expect_revision(current.revision, Some(revision))?;
        let mut previous: Profile =
            serde_json::from_str(&before.ok_or("没有旧版偏好")?).map_err(|_| "无法读取历史偏好")?;
        previous.revision = current.revision;
        previous.updated_at = current.updated_at;
        save_profile(tx, &current, &previous, writer)?
    };
    changed.ok_or_else(|| "内容没有变化".into())
}

#[derive(Serialize)]
pub struct HistoryItem {
    pub id: i64,
    pub action: String,
    pub label: String,
    pub source: String,
    pub created_at: i64,
    pub can_undo: bool,
    pub run_id: Option<i64>,
    pub before: Option<serde_json::Value>,
    pub after: serde_json::Value,
}

pub fn changes(conn: &Connection, before_id: Option<i64>) -> rusqlite::Result<Vec<HistoryItem>> {
    let mut stmt = conn.prepare(
        "SELECT c.id,c.action,c.label,c.source,c.created_at,
        c.revision=CASE WHEN c.word_id IS NULL THEN p.revision ELSE COALESCE(w.revision,-1) END,
        c.run_id,c.before_json,c.after_json
        FROM study_changes c LEFT JOIN words w ON w.id=c.word_id CROSS JOIN learning_profile p
        WHERE c.id<? ORDER BY c.id DESC LIMIT 30",
    )?;
    let rows = stmt
        .query_map([before_id.unwrap_or(i64::MAX)], |r| {
            let before: Option<String> = r.get(7)?;
            let after: String = r.get(8)?;
            Ok(HistoryItem {
                id: r.get(0)?,
                action: r.get(1)?,
                label: r.get(2)?,
                source: r.get(3)?,
                created_at: r.get(4)?,
                can_undo: r.get(5)?,
                run_id: r.get(6)?,
                before: before.and_then(|s| serde_json::from_str(&s).ok()),
                after: serde_json::from_str(&after).unwrap_or_default(),
            })
        })?
        .collect();
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book() -> Connection {
        let mut conn = db::open(std::path::Path::new(":memory:")).unwrap();
        install(&mut conn).unwrap();
        conn
    }
    fn apply_one(conn: &mut Connection, word: &WordItem, edit: Edit) -> Result<(), String> {
        let tx = conn.transaction().unwrap();
        apply(&tx, &word.group_id, &edit, Some(word.revision), MANUAL)?;
        tx.commit().unwrap();
        Ok(())
    }

    #[test]
    fn starter_survives_scanning_and_archived_entries_can_be_restored_with_their_results() {
        let mut conn = book();
        let words = db::list_words(&conn, STARTER).unwrap();
        assert_eq!(words.len(), 40);
        assert!(words
            .iter()
            .all(|w| !w.example.is_empty() && !w.example_zh.is_empty() && !w.kana.is_empty()));
        let id = words[0].id;
        db::record_quiz_result(&conn, id, true).unwrap();
        let before = db::word_by_id(&conn, id).unwrap();
        apply_one(&mut conn, &before, Edit::Archive { id }).unwrap();
        let groups = db::list_word_groups(&conn).unwrap();
        assert_eq!(groups[0].word_count, 39);
        assert!(!db::planned_words(&conn, STARTER)
            .unwrap()
            .iter()
            .any(|w| w.id == id));
        let dir = tempfile::tempdir().unwrap();
        crate::study::scan(dir.path())
            .unwrap()
            .apply(&mut conn)
            .unwrap();
        install(&mut conn).unwrap();
        assert_eq!(db::enabled_group(&conn).unwrap().unwrap().word_count, 39);
        let archived = db::archived_words(&conn).unwrap().remove(0);
        apply_one(&mut conn, &archived, Edit::Restore { id }).unwrap();
        let restored = db::word_by_id(&conn, id).unwrap();
        assert_eq!(
            (restored.correct_count, restored.mastery.as_str()),
            (1, "shaky")
        );
        assert_eq!(restored.example, before.example);
        assert_eq!(restored.next_review_at, before.next_review_at);
        assert!(db::archived_words(&conn).unwrap().is_empty());
    }

    #[test]
    fn self_rating_does_not_forge_or_erase_attempts() {
        let mut conn = book();
        let original = db::list_words(&conn, STARTER).unwrap().remove(0);
        let id = original.id;
        apply_one(
            &mut conn,
            &original,
            Edit::Mark {
                id,
                mastery: "mastered".into(),
            },
        )
        .unwrap();
        let changed = db::word_by_id(&conn, id).unwrap();
        assert_eq!(
            (
                changed.mastery.as_str(),
                changed.correct_count,
                changed.wrong_count
            ),
            ("mastered", 0, 0)
        );
        assert_eq!(db::enabled_group(&conn).unwrap().unwrap().mastered, 1);
        db::record_quiz_result(&conn, id, false).unwrap();
        let after = db::word_by_id(&conn, id).unwrap();
        assert_eq!(
            (after.mastery.as_str(), after.wrong_count),
            ("forgotten", 1)
        );
        apply_one(
            &mut conn,
            &after,
            Edit::Mark {
                id,
                mastery: "unlearned".into(),
            },
        )
        .unwrap();
        let reset = db::word_by_id(&conn, id).unwrap();
        assert_eq!(
            (reset.mastery.as_str(), reset.wrong_count),
            ("unlearned", 1)
        );
        assert!(apply_one(&mut conn, &original, Edit::Archive { id }).is_err());
    }

    #[test]
    fn undo_checks_revisions_and_never_replays_a_stale_edit() {
        let mut conn = book();
        let word = db::list_words(&conn, STARTER).unwrap().remove(0);
        let id = word.id;
        let tx = conn.transaction().unwrap();
        apply(
            &tx,
            STARTER,
            &Edit::Update {
                id,
                meaning: Some("早上".into()),
                example: None,
                example_zh: None,
            },
            Some(word.revision),
            MANUAL,
        )
        .unwrap();
        tx.commit().unwrap();
        let change = changes(&conn, None).unwrap().remove(0);
        assert!(change.can_undo);
        let tx = conn.transaction().unwrap();
        undo(&tx, change.id).unwrap();
        tx.commit().unwrap();
        assert_eq!(db::word_by_id(&conn, id).unwrap().meaning, word.meaning);
        assert!(!changes(&conn, None).unwrap()[1].can_undo);
        let tx = conn.transaction().unwrap();
        assert!(undo(&tx, change.id).is_err());
    }

    #[test]
    fn imported_cards_can_be_augmented_without_xlsx_reverting_changes() {
        let mut conn = book();
        let list = vec![
            ("猫".into(), "ねこ".into(), "猫".into()),
            ("犬".into(), "いぬ".into(), "狗".into()),
        ];
        db::upsert_word_group(&conn, "动物", "动物.xlsx", &list).unwrap();
        db::set_enabled_group(&mut conn, Some("动物")).unwrap();
        install(&mut conn).unwrap();
        let words = db::list_words(&conn, "动物").unwrap();
        apply_one(&mut conn, &words[0], Edit::Archive { id: words[0].id }).unwrap();
        apply_one(
            &mut conn,
            &words[1],
            Edit::Update {
                id: words[1].id,
                meaning: Some("小狗".into()),
                example: Some("犬がいます。".into()),
                example_zh: Some("有只狗。".into()),
            },
        )
        .unwrap();
        let tx = conn.transaction().unwrap();
        let edit = Edit::Add {
            word: "鳥".into(),
            kana: "とり".into(),
            meaning: "鸟".into(),
            example: "鳥が飛んでいます。".into(),
            example_zh: "鸟儿正在飞翔。".into(),
        };
        assert!(apply(&tx, "动物", &edit, None, MANUAL).unwrap().is_some());
        assert!(apply(&tx, "动物", &edit, None, MANUAL).unwrap().is_none());
        tx.commit().unwrap();
        db::upsert_word_group(&conn, "动物", "动物.xlsx", &list).unwrap();
        let now = db::enabled_group_words(&conn).unwrap();
        assert_eq!(now.len(), 2);
        assert_eq!(now[0].meaning, "小狗");
        assert_eq!(now[1].word, "鳥");
        assert_eq!(db::archived_words(&conn).unwrap()[0].word, "猫");
    }
}
