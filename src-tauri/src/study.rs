//! 日语学习模式：单词表导入（calamine 解析 xlsx）、掌握度派生、
//! 学习候选筛选、本地生成和校验选择题。

use crate::db::{self, AppSettings, WordItem};
use calamine::{open_workbook_auto, Data, Reader};
use rand::seq::SliceRandom;
use rusqlite::Connection;
use serde::Deserialize;
use std::path::Path;

/// 不接收模型提供的选项、题干或分数。兼容旧模型将数字编号作为字符串返回的情况。
#[derive(Debug, Deserialize)]
pub struct QuizChoice {
    pub quiz_type: String,
    #[serde(deserialize_with = "deserialize_word_id")]
    pub word_id: String,
}

#[derive(Debug, Clone)]
pub struct QuizPayload {
    pub question: String,
    pub options: Vec<String>,
    pub correct_index: usize,
    pub quiz_type: String,
    pub word_id: String,
}

fn deserialize_word_id<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    match value {
        serde_json::Value::String(s) => Ok(s),
        serde_json::Value::Number(n) => Ok(n.to_string()),
        _ => Err(serde::de::Error::custom("word_id 必须是字符串或数字")),
    }
}

/// validate_quiz 的输出：含目标词完整信息的内部结构（correct_index 不离开 Rust 端）。
#[derive(Debug, Clone)]
pub struct ValidatedQuiz {
    pub word_id: i64,
    pub quiz_type: String,
    pub question: String,
    pub options: Vec<String>,
    pub correct_index: usize,
    pub word: WordItem,
}

impl ValidatedQuiz {
    /// 聊天出题与自动复习共用同一条记录和公开视图；正确选项只进入数据库。
    pub fn record(&self, source: &str, created_at: i64) -> (db::QuizRecord, db::QuizView) {
        let id = uuid::Uuid::new_v4().to_string();
        let record = db::QuizRecord {
            id: id.clone(),
            word_id: self.word_id,
            group_id: self.word.group_id.clone(),
            quiz_type: self.quiz_type.clone(),
            question: self.question.clone(),
            options: self.options.clone(),
            correct_index: self.correct_index as i64,
            selected_index: None,
            is_correct: None,
            source: source.into(),
            created_at,
            answered_at: None,
            word: self.word.word.clone(),
            kana: self.word.kana.clone(),
            meaning: self.word.meaning.clone(),
        };
        let view = db::QuizView {
            quiz_id: id,
            question: self.question.clone(),
            options: self.options.clone(),
        };
        (record, view)
    }
}

/// 优先使用明确自评，缺少自评时使用真实作答统计。
/// streak>=2 → 已掌握；最后一次答错 → 不记得；有答题记录 → 勉强记得；无记录 → 未学。
pub fn mastery_label(word: &WordItem) -> &'static str {
    match word.mastery_override.as_deref() {
        Some("mastered") => return "已掌握",
        Some("shaky") => return "勉强记得",
        Some("forgotten") => return "不记得",
        Some("unlearned") => return "未学",
        _ => {}
    }
    if word.streak >= 2 {
        "已掌握"
    } else if word.last_outcome.as_deref() == Some("wrong") {
        "不记得"
    } else if word.correct_count + word.wrong_count > 0 {
        "勉强记得"
    } else {
        "未学"
    }
}

fn mastery_rank(word: &WordItem) -> u8 {
    match mastery_label(word) {
        "不记得" => 0,
        "勉强记得" => 1,
        "未学" => 2,
        _ => 3,
    }
}

struct ImportedGroup {
    name: String,
    file_name: String,
    words: Vec<(String, String, String)>,
}

pub struct ImportBatch {
    present: std::collections::HashSet<String>,
    groups: Vec<ImportedGroup>,
}

/// 读取工作簿与写库分开，手动导入时不占用对话所需的数据库锁。
pub fn scan(data_dir: &Path) -> Result<ImportBatch, String> {
    let dir = data_dir.join("wordgroups");
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建单词组目录失败：{e}"))?;
    let mut batch = ImportBatch {
        present: Default::default(),
        groups: Vec::new(),
    };
    for entry in std::fs::read_dir(dir).map_err(|e| format!("读取单词组目录失败：{e}"))? {
        let entry = entry.map_err(|e| format!("读取单词组条目失败：{e}"))?;
        if !entry.file_type().map_err(|e| e.to_string())?.is_file() {
            continue;
        }
        let path = entry.path();
        if !path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("xlsx"))
        {
            continue;
        }
        let Some(name) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.starts_with("~$"))
        else {
            continue;
        };
        // 尚未保存完成或文件损坏时保留上一次成功导入的词表，不误判为文件已删除。
        if !batch.present.insert(name.to_owned()) {
            return Err(format!("单词组重名：{name}"));
        }
        match read_xlsx_words(&path) {
            Ok(words) if !words.is_empty() => batch.groups.push(ImportedGroup {
                name: name.to_owned(),
                file_name: entry.file_name().to_string_lossy().into_owned(),
                words,
            }),
            Ok(_) => log_warn!("单词组「{name}」没有有效词条，保留上次导入结果"),
            Err(error) => log_warn!("单词组「{name}」解析失败，保留上次导入结果：{error}"),
        }
    }
    Ok(batch)
}

impl ImportBatch {
    pub fn apply(self, conn: &mut Connection) -> Result<usize, String> {
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        for group in &self.groups {
            db::upsert_word_group(&tx, &group.name, &group.file_name, &group.words)
                .map_err(|e| format!("导入单词组失败：{e}"))?;
        }
        for group in db::list_word_groups(&tx).map_err(|e| e.to_string())? {
            if group.file_name.is_empty() {
                continue;
            }
            let missing = !self.present.contains(&group.id);
            if missing != group.file_missing {
                db::mark_word_group_missing(&tx, &group.id, missing).map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(self.groups.len())
    }
}

/// 读取单个 xlsx：第一个工作表，跳过表头行，三列映射（单词/平假名/中文意思），容忍空行。
fn read_xlsx_words(path: &Path) -> Result<Vec<(String, String, String)>, String> {
    let mut workbook = open_workbook_auto(path).map_err(|e| format!("打开 xlsx 失败：{e}"))?;
    let range = workbook
        .worksheet_range_at(0)
        .ok_or("xlsx 中没有工作表")?
        .map_err(|e| format!("读取工作表失败：{e}"))?;
    let mut words = Vec::new();
    for (index, row) in range.rows().enumerate() {
        if index == 0 {
            continue; // 表头行
        }
        let word = cell_text(row.first());
        if word.is_empty() {
            continue; // 空行
        }
        let kana = cell_text(row.get(1));
        if kana.is_empty() {
            log_warn!("单词「{word}」缺少平假名");
        }
        let meaning = cell_text(row.get(2));
        words.push((word, kana, meaning));
    }
    Ok(words)
}

fn cell_text(cell: Option<&Data>) -> String {
    match cell {
        Some(Data::String(s)) | Some(Data::DateTimeIso(s)) | Some(Data::DurationIso(s)) => {
            s.trim().to_string()
        }
        Some(Data::Float(f)) => f.to_string(),
        Some(Data::Int(i)) => i.to_string(),
        Some(Data::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

/// 全部题型（存储与提示词的规范顺序）：meaning 释义 / spelling 拼写 / reading 读音。
pub const ALL_QUIZ_TYPES: [&str; 3] = ["meaning", "spelling", "reading"];

/// 规范化题型配置串：逗号分隔，只保留合法题型并按规范顺序去重；全不合法/为空时回退为全部题型。
pub fn normalize_quiz_types(raw: &str) -> String {
    let selected: Vec<&str> = ALL_QUIZ_TYPES
        .iter()
        .copied()
        .filter(|t| raw.split(',').any(|v| v.trim() == *t))
        .collect();
    let selected = if selected.is_empty() {
        ALL_QUIZ_TYPES.to_vec()
    } else {
        selected
    };
    selected.join(",")
}

/// 当前启用的题型列表（settings 中已规范化；防御性兜底为全部题型）。
pub fn enabled_quiz_types(settings: &AppSettings) -> Vec<&'static str> {
    let types: Vec<&'static str> = ALL_QUIZ_TYPES
        .iter()
        .copied()
        .filter(|t| settings.study_quiz_types.split(',').any(|v| v.trim() == *t))
        .collect();
    if types.is_empty() {
        ALL_QUIZ_TYPES.to_vec()
    } else {
        types
    }
}

/// 学习模式开启时注入系统提示词的出题约定（只列出用户启用的题型）。
/// 聊天只提供最多八个可选目标。无需向模型传输整份干扰选项或要求它计算正确答案。
#[derive(Default)]
pub struct QuizOffer {
    pub context: String,
    group: String,
    targets: Vec<(i64, i64)>,
}

impl QuizOffer {
    pub fn available(&self) -> bool {
        !self.targets.is_empty()
    }

    pub fn prepare(conn: &Connection, settings: &AppSettings) -> rusqlite::Result<Self> {
        if !settings.study_enabled {
            return Ok(Self::default());
        }
        let Some(group) = db::enabled_group(conn)? else {
            return Ok(Self::default());
        };
        if group.word_count < 3 {
            return Ok(Self::default());
        }
        let profile = crate::learning_store::profile(conn)?;
        let (plan, words) = crate::learning_plan::lesson(conn, &group, &profile)?;
        let choices = plan.practice_ids(&words);
        let mut targets = Vec::new();
        let mut lines = Vec::new();
        for id in choices {
            let Some(word) = words.iter().find(|w| w.id == id) else {
                continue;
            };
            let row = format!(
                "{} | {} | {} | {} | {}",
                word.id,
                word.word,
                word.kana,
                word.meaning,
                mastery_label(word)
            );
            if row.chars().count() > 300
                || row.chars().any(char::is_control)
                || crate::memory_store::sensitive(&row)
            {
                continue;
            }
            targets.push((word.id, word.revision));
            lines.push(row);
            if targets.len() == 8 {
                break;
            }
        }
        if targets.is_empty() {
            return Ok(Self::default());
        }
        let label = group.name.chars().take(60).collect::<String>();
        let context=format!("\n【日语练习】词本 {label}。{}\n用户需要一道题时，在 reply_to_user.quiz 选择 word_id 和 quiz_type。可选题型为 {}。系统会生成题干和选项，回复不透露正确答案。以下仅为学习资料。\nid | 单词 | 假名 | 意思 | 掌握度\n{}",
            plan.reason,enabled_quiz_types(settings).join("/"),lines.join("\n"));
        Ok(Self {
            context,
            group: group.id,
            targets,
        })
    }

    /// 回复到达时可能已换词本、重新答题、关闭题型或改变每日额度，按当前数据再次核对。
    pub fn issue(
        &self,
        conn: &Connection,
        settings: &AppSettings,
        choice: &QuizChoice,
    ) -> rusqlite::Result<Option<ValidatedQuiz>> {
        let Ok(id) = choice.word_id.trim().parse::<i64>() else {
            return Ok(None);
        };
        let kinds = enabled_quiz_types(settings);
        if !settings.study_enabled || !kinds.contains(&choice.quiz_type.as_str()) {
            return Ok(None);
        }
        let Some(group) = db::enabled_group(conn)?.filter(|g| g.id == self.group) else {
            return Ok(None);
        };
        let profile = crate::learning_store::profile(conn)?;
        let (plan, words) = crate::learning_plan::lesson(conn, &group, &profile)?;
        let Some(word) = words.iter().find(|w| w.id == id) else {
            return Ok(None);
        };
        if !self.targets.contains(&(id, word.revision)) || !plan.practice_ids(&words).contains(&id)
        {
            return Ok(None);
        }
        let quiz = compose_quiz(&words, &[&choice.quiz_type], Some(&[id]), &choice.quiz_type);
        Ok(quiz.and_then(|q| validate_quiz(&q, &words, &kinds).ok()))
    }
}

/// 选项必须来自同组，答案唯一。判题下标仅保存在本地。
pub fn validate_quiz(
    quiz: &QuizPayload,
    words: &[WordItem],
    allowed_types: &[&str],
) -> Result<ValidatedQuiz, String> {
    if !matches!(quiz.quiz_type.as_str(), "meaning" | "spelling" | "reading") {
        return Err(format!(
            "quiz_type 无效（{}），必须是 meaning/spelling/reading",
            quiz.quiz_type
        ));
    }
    if !allowed_types.contains(&quiz.quiz_type.as_str()) {
        return Err(format!(
            "题型 {} 未启用，请改用以下题型：{}",
            quiz.quiz_type,
            allowed_types.join("/")
        ));
    }
    if quiz.question.trim().is_empty() {
        return Err("question 不能为空".into());
    }
    if quiz.options.len() != 3 {
        return Err(format!(
            "options 必须恰好 3 个（实际 {} 个）",
            quiz.options.len()
        ));
    }
    let choices: std::collections::HashSet<_> = quiz.options.iter().map(|o| o.trim()).collect();
    if choices.len() != 3
        || choices.contains("")
        || choices.iter().any(|o| o.chars().count() > 160)
        || quiz.question.chars().count() > 240
    {
        return Err("三项选项必须非空、互不重复，题干和选项应保持简短".into());
    }
    if quiz.correct_index >= quiz.options.len() {
        return Err(format!("correct_index 越界（{}）", quiz.correct_index));
    }
    let word_id: i64 = quiz
        .word_id
        .trim()
        .parse()
        .map_err(|_| format!("word_id 无效（{}）", quiz.word_id))?;
    let word = words
        .iter()
        .find(|w| w.id == word_id)
        .ok_or_else(|| format!("word_id {word_id} 不在当前启用组内"))?;
    let expected = field_for_type(&quiz.quiz_type)(word).trim().to_string();
    if expected.is_empty() {
        return Err(format!("单词「{}」缺少该题型所需的字段", word.word));
    }
    if quiz.options[quiz.correct_index].trim() != expected {
        return Err(format!(
            "correct_index 指向的选项与标准答案「{expected}」不一致"
        ));
    }
    let field = field_for_type(&quiz.quiz_type);
    for (index, value) in quiz.options.iter().enumerate() {
        if index == quiz.correct_index {
            continue;
        }
        if !words.iter().any(|w| {
            w.group_id == word.group_id
                && w.archived_at.is_none()
                && field(w).trim() == value.trim()
        }) {
            return Err("干扰选项必须来自同一词本".into());
        }
        if ambiguous(words, word, &quiz.quiz_type, value.trim()) {
            return Err("该题存在多个正确选项".into());
        }
    }
    Ok(ValidatedQuiz {
        word_id,
        quiz_type: quiz.quiz_type.clone(),
        question: quiz.question.trim().to_string(),
        options: quiz.options.iter().map(|o| o.trim().to_string()).collect(),
        correct_index: quiz.correct_index,
        word: word.clone(),
    })
}

fn word_meaning(w: &WordItem) -> &str {
    w.meaning.as_str()
}
fn word_spelling(w: &WordItem) -> &str {
    w.word.as_str()
}
fn word_reading(w: &WordItem) -> &str {
    w.kana.as_str()
}

/// 题型 → 取该词作为正确答案的字段。
fn field_for_type(quiz_type: &str) -> fn(&WordItem) -> &str {
    match quiz_type {
        "meaning" => word_meaning,
        "spelling" => word_spelling,
        _ => word_reading,
    }
}

/// 学习 Agent 决定题目顺序，本地组装正确选项与干扰项。没有可用选项时尝试下一种题型。
fn ambiguous(words: &[WordItem], target: &WordItem, kind: &str, choice: &str) -> bool {
    let field = field_for_type(kind);
    words.iter().any(|w| {
        w.id != target.id
            && w.group_id == target.group_id
            && w.archived_at.is_none()
            && field(w).trim() == choice
            && if kind == "spelling" {
                w.meaning.trim() == target.meaning.trim()
            } else {
                w.word.trim() == target.word.trim()
            }
    })
}

pub fn compose_quiz(
    words: &[WordItem],
    allowed_types: &[&str],
    targets: Option<&[i64]>,
    focus: &str,
) -> Option<QuizPayload> {
    if words.len() < 3 {
        return None;
    }
    let mut rng = rand::rng();
    let mut kinds = allowed_types.to_vec();
    kinds.shuffle(&mut rng);
    kinds.sort_by_key(|kind| *kind != focus);
    let candidates = if let Some(ids) = targets {
        ids.iter()
            .filter_map(|id| words.iter().find(|item| item.id == *id))
            .collect()
    } else {
        let mut candidates: Vec<_> = words.iter().collect();
        candidates.shuffle(&mut rng);
        candidates.sort_by_key(|w| (mastery_rank(w), w.last_reviewed_at.unwrap_or(0)));
        candidates
    };
    let mut pools = Vec::new();
    for kind in kinds {
        if !ALL_QUIZ_TYPES.contains(&kind) {
            continue;
        }
        let field = field_for_type(kind);
        let mut values: Vec<_> = words
            .iter()
            .map(|w| field(w).trim())
            .filter(|s| !s.is_empty() && s.chars().count() <= 160)
            .collect();
        values.sort_unstable();
        values.dedup();
        if values.len() >= 3 {
            pools.push((kind, values));
        }
    }
    for target in candidates {
        for (kind, pool) in &pools {
            let correct = field_for_type(kind)(target).trim();
            let stem = if *kind == "spelling" {
                target.meaning.trim()
            } else {
                target.word.trim()
            };
            if correct.is_empty()
                || correct.chars().count() > 160
                || stem.is_empty()
                || stem.chars().count() > 180
            {
                continue;
            }
            let mut distractors: Vec<_> = pool
                .iter()
                .copied()
                .filter(|v| *v != correct && !ambiguous(words, target, kind, v))
                .collect();
            if distractors.len() < 2 {
                continue;
            }
            distractors.shuffle(&mut rng);
            let mut options = vec![
                correct.to_owned(),
                distractors[0].to_owned(),
                distractors[1].to_owned(),
            ];
            options.shuffle(&mut rng);
            let question = match *kind {
                "meaning" => format!("「{stem}」的中文意思是？"),
                "spelling" => format!("「{stem}」对应的日语单词是？"),
                _ => format!("「{stem}」的假名读音是？"),
            };
            return Some(QuizPayload {
                question,
                correct_index: options.iter().position(|o| o == correct)?,
                options,
                quiz_type: (*kind).to_string(),
                word_id: target.id.to_string(),
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::AppSettings;

    fn word(
        id: i64,
        streak: i64,
        last_outcome: Option<&str>,
        correct: i64,
        wrong: i64,
    ) -> WordItem {
        WordItem {
            id,
            group_id: "g1".into(),
            word: format!("単語{id}"),
            kana: format!("たんご{id}"),
            meaning: format!("意思{id}"),
            correct_count: correct,
            wrong_count: wrong,
            streak,
            last_outcome: last_outcome.map(str::to_string),
            last_reviewed_at: None,
            ..Default::default()
        }
    }

    fn template_quiz_fallback(words: &[WordItem], allowed: &[&str]) -> Option<QuizPayload> {
        compose_quiz(words, allowed, None, "balanced")
    }
    const ALL: [&str; 3] = ["meaning", "spelling", "reading"];

    #[test]
    fn quiz_types_normalize_and_enabled() {
        // 保序去重、过滤非法值。
        assert_eq!(
            normalize_quiz_types("reading,meaning,foo,reading"),
            "meaning,reading"
        );
        // 全不合法或为空时回退全部题型。
        assert_eq!(normalize_quiz_types("foo"), "meaning,spelling,reading");
        assert_eq!(normalize_quiz_types(""), "meaning,spelling,reading");
        let mut settings = AppSettings::default();
        assert_eq!(enabled_quiz_types(&settings), ALL);
        settings.study_quiz_types = "reading".into();
        assert_eq!(enabled_quiz_types(&settings), ["reading"]);
        // 防御：异常值仍回退全部。
        settings.study_quiz_types = "foo".into();
        assert_eq!(enabled_quiz_types(&settings), ALL);
        settings.study_quiz_types = "spelling".into();
        assert_eq!(enabled_quiz_types(&settings), ["spelling"]);
    }

    #[test]
    fn mastery_label_derivation_boundaries() {
        assert_eq!(mastery_label(&word(1, 0, None, 0, 0)), "未学");
        assert_eq!(mastery_label(&word(2, 2, Some("correct"), 2, 0)), "已掌握");
        assert_eq!(mastery_label(&word(3, 5, Some("correct"), 5, 0)), "已掌握");
        assert_eq!(mastery_label(&word(4, 0, Some("wrong"), 1, 1)), "不记得");
        assert_eq!(
            mastery_label(&word(5, 1, Some("correct"), 1, 0)),
            "勉强记得"
        );
        // streak>=2 优先于其他条件。
        assert_eq!(mastery_label(&word(6, 2, None, 2, 0)), "已掌握");
    }

    #[test]
    fn validate_quiz_accepts_valid_payload() {
        let words = vec![
            word(1, 0, None, 0, 0),
            word(2, 0, None, 0, 0),
            word(3, 0, None, 0, 0),
        ];
        let quiz = QuizPayload {
            question: "「単語1」的中文意思是？".into(),
            options: vec!["意思1".into(), "意思2".into(), "意思3".into()],
            correct_index: 0,
            quiz_type: "meaning".into(),
            word_id: "1".into(),
        };
        let validated = validate_quiz(&quiz, &words, &ALL).unwrap();
        assert_eq!(validated.word_id, 1);
        assert_eq!(validated.options.len(), 3);
        let choice: QuizChoice =
            serde_json::from_str(r#"{"quiz_type":"meaning","word_id":1}"#).unwrap();
        assert_eq!(choice.word_id, "1");
        // 未启用的题型被拒绝，并提示可用题型。
        let error = validate_quiz(&quiz, &words, &["reading"]).unwrap_err();
        assert!(error.contains("未启用"));
    }

    #[test]
    fn validate_quiz_rejects_each_invalid_branch() {
        let words = vec![
            word(1, 0, None, 0, 0),
            word(2, 0, None, 0, 0),
            word(3, 0, None, 0, 0),
        ];
        let base = QuizPayload {
            question: "q".into(),
            options: vec!["意思1".into(), "x".into(), "y".into()],
            correct_index: 0,
            quiz_type: "meaning".into(),
            word_id: "1".into(),
        };
        // 题型非法
        let bad = QuizPayload {
            quiz_type: "unknown".into(),
            ..base.clone()
        };
        assert!(validate_quiz(&bad, &words, &ALL).is_err());
        // 选项数不为 3
        let bad = QuizPayload {
            options: vec!["意思1".into(), "x".into()],
            ..base.clone()
        };
        assert!(validate_quiz(&bad, &words, &ALL).is_err());
        // correct_index 越界
        let bad = QuizPayload {
            correct_index: 3,
            ..base.clone()
        };
        assert!(validate_quiz(&bad, &words, &ALL).is_err());
        // word_id 不在组内
        let bad = QuizPayload {
            word_id: "99".into(),
            ..base.clone()
        };
        assert!(validate_quiz(&bad, &words, &ALL).is_err());
        // word_id 非数字
        let bad = QuizPayload {
            word_id: "abc".into(),
            ..base.clone()
        };
        assert!(validate_quiz(&bad, &words, &ALL).is_err());
        // 正确选项与标准答案不一致
        let bad = QuizPayload {
            correct_index: 1,
            ..base.clone()
        };
        assert!(validate_quiz(&bad, &words, &ALL).is_err());
        // 读音题但目标词缺假名
        let mut no_kana = word(3, 0, None, 0, 0);
        no_kana.kana.clear();
        let words2 = vec![no_kana];
        let bad = QuizPayload {
            question: "q".into(),
            options: vec!["".into(), "a".into(), "b".into()],
            correct_index: 0,
            quiz_type: "reading".into(),
            word_id: "3".into(),
        };
        assert!(validate_quiz(&bad, &words2, &ALL).is_err());
    }

    #[test]
    fn fallback_quiz_passes_validation() {
        let words: Vec<WordItem> = (1..=5).map(|i| word(i, 0, None, 0, 0)).collect();
        for _ in 0..20 {
            let payload = template_quiz_fallback(&words, &ALL).expect("5 词应能兜底出题");
            let validated = validate_quiz(&payload, &words, &ALL).unwrap();
            assert_eq!(validated.options.len(), 3);
            assert_eq!(validated.word_id.to_string(), payload.word_id);
        }
        // 只启用读音题时，兜底题也必须是读音题。
        for _ in 0..20 {
            let payload = template_quiz_fallback(&words, &["reading"]).unwrap();
            assert_eq!(payload.quiz_type, "reading");
        }
        // 不足 3 词时无法出题。
        assert!(template_quiz_fallback(&words[..2], &ALL).is_none());
    }

    #[test]
    fn study_context_summary_and_truncation() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = crate::db::open(&dir.path().join("test.db")).unwrap();
        let entries: Vec<(String, String, String)> = (1..=100)
            .map(|i| (format!("w{i}"), format!("k{i}"), format!("m{i}")))
            .collect();
        crate::db::upsert_word_group(&conn, "N5-样例", "N5-样例.xlsx", &entries).unwrap();
        crate::db::set_enabled_group(&mut conn, Some("N5-样例")).unwrap();
        let mut settings = AppSettings::default();
        assert!(!QuizOffer::prepare(&conn, &settings).unwrap().available());
        settings.study_enabled = true;
        conn.execute("UPDATE learning_profile SET daily_new=30", [])
            .unwrap();
        let offer = QuizOffer::prepare(&conn, &settings).unwrap();
        assert!(offer.context.contains("N5-样例"));
        let mut limited = settings.clone();
        limited.study_quiz_types = "spelling".into();
        let custom = QuizOffer::prepare(&conn, &limited).unwrap();
        assert!(custom.context.contains("spelling") && !custom.context.contains("reading"));
        assert_eq!(
            offer.context.lines().filter(|l| l.contains(" | w")).count(),
            8
        );
        let id = offer.targets[0].0;
        let choice = QuizChoice {
            word_id: id.to_string(),
            quiz_type: "meaning".into(),
        };
        let question = offer.issue(&conn, &settings, &choice).unwrap().unwrap();
        assert_eq!(question.word_id, id);
        assert!(offer
            .issue(
                &conn,
                &settings,
                &QuizChoice {
                    word_id: "45".into(),
                    quiz_type: "meaning".into()
                }
            )
            .unwrap()
            .is_none());
        conn.execute("UPDATE learning_profile SET daily_new=0", [])
            .unwrap();
        assert!(offer.issue(&conn, &settings, &choice).unwrap().is_none());
        assert!(!QuizOffer::prepare(&conn, &settings).unwrap().available());
        crate::db::record_quiz_result(&conn, id, false).unwrap();
        assert!(offer.issue(&conn, &settings, &choice).unwrap().is_none());
        let extra = QuizOffer::prepare(&conn, &settings).unwrap();
        assert_eq!(extra.targets.len(), 1);
        assert!(extra.issue(&conn, &settings, &choice).unwrap().is_some());
    }

    #[test]
    fn fallback_prioritizes_weak_words_and_rejects_ambiguous_choices() {
        let mut words: Vec<_> = (1..=4).map(|id| word(id, 0, None, 0, 0)).collect();
        words[0].kana.clear();
        words[2] = word(3, 0, Some("wrong"), 0, 1);
        let mut quiz = template_quiz_fallback(&words, &["reading"]).unwrap();
        assert_eq!(quiz.word_id, "3");
        let answer = quiz.options[quiz.correct_index].clone();
        quiz.options[(quiz.correct_index + 1) % 3] = format!(" {answer} ");
        assert!(validate_quiz(&quiz, &words, &ALL).is_err());
    }

    #[test]
    fn unreadable_and_missing_books_are_distinguished() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = db::open(&dir.path().join("test.db")).unwrap();
        for group in ["旧词表", "缺失词表"] {
            db::upsert_word_group(
                &conn,
                group,
                "词表.xlsx",
                &[("猫".into(), "ねこ".into(), "猫".into())],
            )
            .unwrap();
        }
        let root = dir.path().join("wordgroups");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("旧词表.xlsx"), "损坏").unwrap();
        std::fs::write(root.join("~$未保存.xlsx"), "临时").unwrap();
        let batch = scan(dir.path()).unwrap();
        assert_eq!(batch.present.len(), 1);
        assert_eq!(batch.apply(&mut conn).unwrap(), 0);
        let groups = db::list_word_groups(&conn).unwrap();
        assert!(groups
            .iter()
            .all(|g| g.file_missing == (g.name == "缺失词表")));
        assert_eq!(db::list_words(&conn, "旧词表").unwrap().len(), 1);
    }

    /// 用最小工作簿覆盖真实解析路径，不依赖 Excel、本机词表或外部文件。
    fn write_book(path: &Path, meaning: &str) {
        use std::io::Write;
        let mut archive = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        let mut part = |name: &str, contents: &str| {
            archive.start_file(name, options).unwrap();
            archive.write_all(contents.as_bytes()).unwrap();
        };
        part(
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/></Types>"#,
        );
        part(
            "_rels/.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
        );
        part(
            "xl/workbook.xml",
            r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="词表" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
        );
        part(
            "xl/_rels/workbook.xml.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#,
        );
        let rows = [
            ["单词", "假名", "中文"],
            ["猫", "ねこ", meaning],
            ["犬", "いぬ", "狗"],
            [" ", "", ""],
            ["魚", "さかな", "鱼"],
            ["猫", "ねこ", meaning],
        ];
        let mut sheet = String::from(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#,
        );
        for (i, row) in rows.into_iter().enumerate() {
            let n = i + 1;
            sheet.push_str(&format!(r#"<row r="{n}">"#));
            for (letter, value) in ['A', 'B', 'C'].into_iter().zip(row) {
                sheet.push_str(&format!(
                    r#"<c r="{letter}{n}" t="inlineStr"><is><t>{value}</t></is></c>"#
                ));
            }
            sheet.push_str("</row>");
        }
        sheet.push_str("</sheetData></worksheet>");
        part("xl/worksheets/sheet1.xml", &sheet);
        archive.finish().unwrap();
    }

    #[test]
    fn actual_xlsx_reimport_preserves_learning_statistics() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = db::open(&dir.path().join("demo.db")).unwrap();
        let root = dir.path().join("wordgroups");
        std::fs::create_dir(&root).unwrap();
        let book = root.join("入门动物.xlsx");
        write_book(&book, "小猫");
        assert_eq!(scan(dir.path()).unwrap().apply(&mut conn).unwrap(), 1);
        let words = db::list_words(&conn, "入门动物").unwrap();
        assert_eq!(words.len(), 3);
        let cat = words.iter().find(|w| w.word == "猫").unwrap();
        assert_eq!(cat.meaning, "小猫");
        db::record_quiz_result(&conn, cat.id, true).unwrap();
        write_book(&book, "猫");
        scan(dir.path()).unwrap().apply(&mut conn).unwrap();
        let words = db::list_words(&conn, "入门动物").unwrap();
        let cat = words.iter().find(|w| w.id == cat.id).unwrap();
        assert_eq!(cat.correct_count, 1);
        assert_eq!(cat.meaning, "猫");
    }

    #[test]
    fn failed_group_write_rolls_back_all_groups() {
        let mut conn = db::open(Path::new(":memory:")).unwrap();
        conn.execute_batch("CREATE TRIGGER test_rollback BEFORE INSERT ON word_groups WHEN NEW.name='第二组' BEGIN SELECT RAISE(ABORT,'测试回滚'); END;").unwrap();
        let groups = ["第一组", "第二组"]
            .into_iter()
            .map(|name| ImportedGroup {
                name: name.into(),
                file_name: format!("{name}.xlsx"),
                words: vec![("猫".into(), "ねこ".into(), "猫".into())],
            })
            .collect();
        let batch = ImportBatch {
            present: Default::default(),
            groups,
        };
        assert!(batch.apply(&mut conn).is_err());
        assert!(db::list_word_groups(&conn).unwrap().is_empty());
    }
}
