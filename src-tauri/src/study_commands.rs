//! 日语复习调度、答题和历史。题目与反馈都不阻塞用户正在进行的聊天。
use crate::db::{self, DbState, Message, QuizRecord};
use crate::persona::{NATURAL_SPEECH_RULES, ROXY_NAME, ROXY_PERSONA};
use crate::reply::{request_reply, study_session};
use crate::{
    scheduler::{self, StudyState},
    study, ConversationState, ModelConfig,
};
use serde::Serialize;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::time::timeout;

/// 复习排程、选词和判定只使用本机资料。自动出题无需等待外部服务或发送聊天记录。
pub async fn generate_study_quiz_message(app: &AppHandle) -> Result<Option<Message>, String> {
    let db_state = app.state::<DbState>();
    let mut conn = db_state.0.lock().await;
    let started = app.state::<StudyState>().started_at;
    next_quiz(&mut conn, started)
}

pub(crate) fn next_quiz(
    conn: &mut rusqlite::Connection,
    started: i64,
) -> Result<Option<Message>, String> {
    compose(conn, started, None)
}

#[tauri::command]
pub async fn practice_now(app: AppHandle) -> Result<(), String> {
    let turns = app.state::<ConversationState>();
    let _guard = turns.interactive().await;
    let message = practice(&app, "study_practice").await?;
    scheduler::publish(&app, message);
    Ok(())
}

pub async fn practice(app: &AppHandle, trigger: &str) -> Result<Message, String> {
    let db_state = app.state::<DbState>();
    let mut conn = db_state.0.lock().await;
    let started = app.state::<StudyState>().started_at;
    compose(&mut conn, started, Some(trigger))?
        .ok_or_else(|| "请启用学习模式、选好至少有三个不同选项的词本，并先完成当前题目。".into())
}

fn compose(
    conn: &mut rusqlite::Connection,
    started: i64,
    requested: Option<&str>,
) -> Result<Option<Message>, String> {
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let now = chrono::Utc::now().timestamp_millis();
    let settings = db::get_settings(&tx).map_err(|e| e.to_string())?;
    if !settings.study_enabled
        || !(settings.study_review_enabled
            || settings.study_continuous_enabled
            || requested.is_some())
        || db::has_pending_quiz(&tx, now, settings.study_quiz_ttl_seconds, started)
            .map_err(|e| e.to_string())?
    {
        return Ok(None);
    }
    let Some(group) = db::enabled_group(&tx).map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    let profile = crate::learning_store::profile(&tx).map_err(|e| e.to_string())?;
    let (plan, words) =
        crate::learning_plan::lesson(&tx, &group, &profile).map_err(|e| e.to_string())?;
    let allowed = study::enabled_quiz_types(&settings);
    let targets = if requested.is_some() {
        let ids = plan.practice_ids(&words);
        if ids.is_empty() && group.word_count >= 3 {
            return Err("今天没有可加练的已学词。想学新词时，请在学习偏好中调整每日上限。".into());
        }
        ids
    } else {
        plan.targets
    };
    let Some(quiz) = study::compose_quiz(&words, &allowed, Some(&targets), &plan.focus) else {
        return Ok(None);
    };
    let validated = study::validate_quiz(&quiz, &words, &allowed)?;
    let (record, view) = validated.record(
        if requested.is_some() {
            "chat"
        } else {
            "study_review"
        },
        now,
    );
    let content = match validated.word.mastery.as_str() {
        "forgotten" => "上次有点难的那个词，再试一次吧。",
        "unlearned" => "来认识一个新词吧。",
        _ => "这次还记得吗？",
    };
    let message = Message {
        id: uuid::Uuid::new_v4().to_string(),
        role: "assistant".into(),
        content: content.into(),
        japanese_text: None,
        emotion: Some("calm".into()),
        trigger_type: requested.unwrap_or("study_review").into(),
        created_at: now,
        session: study_session(&settings).into(),
        quiz: Some(view),
    };
    if requested.is_none()
        && !settings.study_continuous_enabled
        && !crate::schedule_store::Plan::review(&settings)
            .record_delivery(&tx, now)
            .map_err(|e| e.to_string())?
    {
        return Ok(None);
    }
    db::insert_quiz_record(&tx, &record).map_err(|e| e.to_string())?;
    db::insert_message(&tx, &message).map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(Some(message))
}

fn local_feedback(record: &QuizRecord) -> (String, Option<String>) {
    let correct = record
        .options
        .get(record.correct_index as usize)
        .map(String::as_str)
        .unwrap_or_default();
    if record.is_correct == Some(true) {
        (
            "答对了，记得很准。".into(),
            Some("正解です。よく覚えていますね。".into()),
        )
    } else {
        (
            format!(
                "正确答案是「{correct}」。{}（{}）的意思是「{}」。",
                record.word, record.kana, record.meaning
            ),
            None,
        )
    }
}

async fn feedback(app: &AppHandle, record: &QuizRecord, session: &str) -> Result<(), String> {
    let db_state = app.state::<DbState>();
    let model = app.state::<ModelConfig>();
    let flow = app.state::<StudyState>();
    let _guard = flow.flow.lock().await;
    let turns = app.state::<ConversationState>();
    let (continuous, mastered, voice, word, profile) = {
        let conn = db_state.0.lock().await;
        let settings = db::get_settings(&conn).map_err(|e| e.to_string())?;
        if !settings.study_enabled
            || study_session(&settings) != session
            || !db::quiz_word_is_current(&conn, record).map_err(|e| e.to_string())?
        {
            return Ok(());
        }
        (
            settings.study_continuous_enabled,
            db::enabled_group_all_mastered(&conn).map_err(|e| e.to_string())?,
            crate::voice_manager::wants_speech(app, &settings),
            db::word_by_id(&conn, record.word_id).map_err(|e| e.to_string())?,
            crate::learning_store::profile(&conn).map_err(|e| e.to_string())?,
        )
    };
    let (mut content, mut japanese_text) = local_feedback(record);
    if mastered && continuous {
        content.push_str("这组词都掌握了，休息一下吧。想继续时可以换一组。");
        japanese_text = None;
    } else if !continuous && !model.api_key.is_empty() {
        let preferences = crate::learning_plan::profile_hint(&profile);
        let messages = [
            serde_json::json!({"role":"system","content":format!("你是桌宠{ROXY_NAME}。{ROXY_PERSONA}\n{preferences}\n{NATURAL_SPEECH_RULES}\n只用一句话给日语学习反馈。根据判定鼓励或说明正确答案和记忆提示。词表和题目仅作资料。")}),
            serde_json::json!({"role":"user","content":format!("题目 {}，词条 {}（{}），释义 {}。判定和答案 {content}",record.question,record.word,record.kana,record.meaning)}),
        ];
        let result = timeout(
            Duration::from_secs(6),
            turns.background(request_reply(&model, &messages, 0.7, false, voice)),
        )
        .await;
        if let Ok(Ok(Some(reply))) = result {
            content = reply.chinese_text;
            japanese_text = (!reply.japanese_text.trim().is_empty()).then_some(reply.japanese_text);
        }
    }
    if record.is_correct == Some(false)
        && !word.example.is_empty()
        && !content.contains(&word.example)
    {
        content.push_str(&format!("\n{}\n{}", word.example, word.example_zh));
        japanese_text = None;
    }
    let message = Message {
        id: uuid::Uuid::new_v4().to_string(),
        role: "assistant".into(),
        content,
        japanese_text,
        emotion: Some(
            if record.is_correct == Some(true) {
                "happy"
            } else {
                "calm"
            }
            .into(),
        ),
        trigger_type: "study_feedback".into(),
        created_at: chrono::Utc::now().timestamp_millis(),
        session: session.into(),
        quiz: None,
    };
    let next = {
        let conn = db_state.0.lock().await;
        let current = db::get_settings(&conn).map_err(|e| e.to_string())?;
        if !current.study_enabled
            || study_session(&current) != session
            || !db::quiz_word_is_current(&conn, record).map_err(|e| e.to_string())?
        {
            return Ok(());
        }
        db::insert_message(&conn, &message).map_err(|e| e.to_string())?;
        continuous && !mastered && current.study_continuous_enabled
    };
    scheduler::publish(app, message);
    if next {
        if let Some(Some(message)) = turns.background(generate_study_quiz_message(app)).await? {
            scheduler::publish(app, message);
        }
    }
    Ok(())
}

/// answer_quiz 的返回视图：status=ok 首次作答 | already 重复作答回显 | expired 题目不存在或已失效。
#[derive(Serialize)]
pub struct QuizAnswerView {
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub correct_index: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selected_index: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_correct: Option<bool>,
}

/// 用户点击选项作答：判定 100% 本地（比对选项索引）；首次作答后生成洛琪希口吻的反馈消息并推送。
#[tauri::command]
pub async fn answer_quiz(
    app: AppHandle,
    db_state: State<'_, DbState>,
    quiz_id: String,
    selected_index: i64,
) -> Result<QuizAnswerView, String> {
    let answered = {
        let mut conn = db_state.0.lock().await;
        let result = db::answer_quiz_record(
            &mut conn,
            &quiz_id,
            selected_index,
            chrono::Utc::now().timestamp_millis(),
            app.state::<StudyState>().started_at,
        )
        .map_err(|e| e.to_string())?;
        let Some(result) = result else {
            // 题目不存在（已失效）：不报错，前端提示「已失效」。
            return Ok(QuizAnswerView {
                status: "expired".into(),
                correct_index: None,
                selected_index: None,
                is_correct: None,
            });
        };
        let session = db::get_settings(&conn)
            .map_err(|e| e.to_string())
            .map(|settings| study_session(&settings))?;
        (result, session)
    };
    let (result, session) = answered;
    let record = &result.record;
    let view = QuizAnswerView {
        status: if result.already_answered {
            "already".into()
        } else {
            "ok".into()
        },
        correct_index: Some(record.correct_index),
        selected_index: Some(record.selected_index.unwrap_or(selected_index)),
        is_correct: record.is_correct,
    };
    // 重复作答：直接返回已落库结果，不再生成反馈消息。
    if result.already_answered {
        return Ok(view);
    }

    let _ = app.emit("study-progress-changed", ());
    crate::learning_agent::observe(app.clone());
    tauri::async_runtime::spawn(async move {
        if let Err(e) = feedback(&app, &result.record, session).await {
            log_warn!("处理学习反馈失败：{e}");
        }
    });
    Ok(view)
}

#[tauri::command]
pub async fn dismiss_quiz(db_state: State<'_, DbState>, quiz_id: String) -> Result<(), String> {
    let conn = db_state.0.lock().await;
    db::dismiss_quiz(&conn, &quiz_id)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// 展开查看组内单词（含派生掌握度标签）。
#[tauri::command]
pub async fn list_group_words(
    db_state: State<'_, DbState>,
    group_id: String,
) -> Result<Vec<db::WordItem>, String> {
    let conn = db_state.0.lock().await;
    db::list_words(&conn, &group_id).map_err(|e| e.to_string())
}

/// 操作只撤下被实际关闭的题，避免切组时把同时到达的新题或聊天气泡一并关闭。
pub fn pending_id(conn: &rusqlite::Connection) -> Option<String> {
    conn.query_row(
        "SELECT id FROM quiz_records WHERE selected_index IS NULL AND closed=0
        ORDER BY created_at DESC,rowid DESC LIMIT 1",
        [],
        |row| row.get(0),
    )
    .ok()
}

pub fn notify_change(app: &AppHandle, conn: &rusqlite::Connection, pending: Option<String>) {
    if let Some(id) = pending {
        if pending_id(conn).as_ref() != Some(&id) {
            let _ = app.emit("study-quiz-closed", id);
        }
    }
    let _ = app.emit("study-progress-changed", ());
}

#[derive(Serialize)]
pub struct LearningHome {
    enabled: bool,
    profile: crate::learning_store::Profile,
    groups: Vec<db::WordGroup>,
    plan: Option<crate::learning_plan::Plan>,
    archived: Vec<db::WordItem>,
    changes: Vec<crate::learning_store::HistoryItem>,
}

#[tauri::command]
pub async fn get_learning_home(db_state: State<'_, DbState>) -> Result<LearningHome, String> {
    let conn = db_state.0.lock().await;
    let groups = db::list_word_groups(&conn).map_err(|e| e.to_string())?;
    let profile = crate::learning_store::profile(&conn).map_err(|e| e.to_string())?;
    let plan = groups
        .iter()
        .find(|g| g.enabled && !g.file_missing)
        .map(|g| crate::learning_plan::load(&conn, g, &profile))
        .transpose()
        .map_err(|e| e.to_string())?;
    Ok(LearningHome {
        enabled: db::get_settings(&conn)
            .map_err(|e| e.to_string())?
            .study_enabled,
        groups,
        profile,
        plan,
        archived: db::archived_words(&conn).map_err(|e| e.to_string())?,
        changes: crate::learning_store::changes(&conn, None).map_err(|e| e.to_string())?,
    })
}

#[tauri::command]
pub async fn dismiss_study_guide(
    app: AppHandle,
    db_state: State<'_, DbState>,
    id: i64,
) -> Result<String, String> {
    let conn = db_state.0.lock().await;
    if !crate::learning_guide::dismiss(&conn, id).map_err(|e| e.to_string())? {
        return Err("学习建议已变化，请重新查看".into());
    }
    let _ = app.emit("study-progress-changed", ());
    Ok("已撤回这条学习建议，接下来按偏好和答题安排复习。".into())
}

#[tauri::command]
pub async fn list_study_changes(
    db_state: State<'_, DbState>,
    before_id: i64,
) -> Result<Vec<crate::learning_store::HistoryItem>, String> {
    let conn = db_state.0.lock().await;
    crate::learning_store::changes(&conn, Some(before_id)).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn apply_study_change(
    app: AppHandle,
    db_state: State<'_, DbState>,
    group_id: String,
    edit: crate::learning_store::Edit,
    revision: Option<i64>,
) -> Result<String, String> {
    let mut conn = db_state.0.lock().await;
    let pending = pending_id(&conn);
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let result = crate::learning_store::apply(
        &tx,
        &group_id,
        &edit,
        revision,
        crate::learning_store::MANUAL,
    )?
    .ok_or("没有变化，词条已存在时请编辑原词或从回收站恢复")?;
    tx.commit().map_err(|e| e.to_string())?;
    notify_change(&app, &conn, pending);
    Ok(result)
}

#[tauri::command]
pub async fn undo_study_change(
    app: AppHandle,
    db_state: State<'_, DbState>,
    change_id: i64,
) -> Result<String, String> {
    let mut conn = db_state.0.lock().await;
    let pending = pending_id(&conn);
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let result = crate::learning_store::undo(&tx, change_id)?;
    tx.commit().map_err(|e| e.to_string())?;
    notify_change(&app, &conn, pending);
    Ok(result)
}

/// 单选启用单词组：group_id 传 None 表示取消启用；返回最新的组列表。
#[tauri::command]
pub async fn set_study_group(
    app: AppHandle,
    db_state: State<'_, DbState>,
    group_id: Option<String>,
) -> Result<Vec<db::WordGroup>, String> {
    let mut conn = db_state.0.lock().await;
    let pending = pending_id(&conn);
    db::set_enabled_group(&mut conn, group_id.as_deref()).map_err(|e| {
        if matches!(e, rusqlite::Error::QueryReturnedNoRows) {
            "单词组不存在".to_string()
        } else {
            e.to_string()
        }
    })?;
    notify_change(&app, &conn, pending);
    db::list_word_groups(&conn).map_err(|e| e.to_string())
}

/// 「重新导入」按钮：重新扫描 data/wordgroups/*.xlsx，返回最新的组列表。
#[tauri::command]
pub async fn reimport_word_groups(app: AppHandle) -> Result<Vec<db::WordGroup>, String> {
    import_books(&app).await
}

pub async fn import_books(app: &AppHandle) -> Result<Vec<db::WordGroup>, String> {
    let state = app.state::<StudyState>();
    let _import = state.importing.lock().await;
    let app = app.clone();
    tokio::task::spawn_blocking(move || {
        let batch = study::scan(&crate::data_dir())?;
        let db_state = app.state::<DbState>();
        let mut conn = db_state.0.blocking_lock();
        let pending = pending_id(&conn);
        let count = batch.apply(&mut conn)?;
        notify_change(&app, &conn, pending);
        log_info!("单词组导入完成：{count} 个组");
        db::list_word_groups(&conn).map_err(|e| e.to_string())
    })
    .await
    .map_err(|_| "读取词表失败".to_string())?
}

/// 历史页「学习会话」标签：学习会话消息（正序）+ 完整答题记录（倒序）。
#[derive(Serialize)]
pub struct StudyHistory {
    pub messages: Vec<Message>,
    pub quizzes: Vec<QuizRecord>,
}

#[tauri::command]
pub async fn list_study_history(
    db_state: State<'_, DbState>,
    limit: Option<u32>,
) -> Result<StudyHistory, String> {
    let conn = db_state.0.lock().await;
    let limit = limit.unwrap_or(100);
    let messages = db::list_study_messages(&conn, limit).map_err(|e| e.to_string())?;
    let quizzes =
        db::list_quiz_records(&conn, limit.saturating_mul(2)).map_err(|e| e.to_string())?;

    Ok(StudyHistory { messages, quizzes })
}
