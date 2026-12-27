use crate::db::{self, DbState, Message};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

use crate::{schedule_store::Plan, ConversationState};

pub struct StudyState {
    pub started_at: i64,
    pub flow: tokio::sync::Mutex<()>,
    pub importing: tokio::sync::Mutex<()>,
}

impl Default for StudyState {
    fn default() -> Self {
        Self {
            started_at: chrono::Utc::now().timestamp_millis(),
            flow: tokio::sync::Mutex::new(()),
            importing: tokio::sync::Mutex::new(()),
        }
    }
}

pub fn start(app: AppHandle) {
    // 可靠提醒独立唤醒，复习或主动搭话的网络等待不能拖延提醒。
    let reminders = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut timer = timer();
        loop {
            timer.tick().await;
            if let Err(error) = deliver_due(&reminders).await {
                log_error!("提醒交付失败：{error}");
            }
        }
    });
    tauri::async_runtime::spawn(async move {
        // 先展示桌宠。词表读完再检查复习，不延迟键盘输入或到期提醒。
        if let Err(error) = crate::study_commands::import_books(&app).await {
            log_warn!("启动时导入单词组失败：{error}");
        }
        let mut timer = timer();
        let mut retry_after = 0;
        loop {
            timer.tick().await;
            if let Err(error) = tick(&app, &mut retry_after).await {
                log_warn!("主动任务失败：{error}");
            }
        }
    });
}

fn timer() -> tokio::time::Interval {
    let mut timer = tokio::time::interval(Duration::from_secs(2));
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    timer
}

pub fn publish(app: &AppHandle, message: Message) {
    if let Err(error) = app.emit("assistant-message", &message) {
        log_warn!("推送消息失败：{error}");
    }
    crate::voice_output::schedule(app.clone(), message);
}

async fn deliver_due(app: &AppHandle) -> Result<(), String> {
    let now = chrono::Utc::now().timestamp_millis();
    let db_state = app.state::<DbState>();
    let reminder = {
        let mut conn = db_state.0.lock().await;
        db::claim_due_reminder(&mut conn, now).map_err(|e| e.to_string())?
    };
    if let Some(item) = reminder {
        log_info!("认领到期提醒：{}", item.occurrence_id);
        let due = chrono::DateTime::from_timestamp_millis(item.scheduled_at_utc)
            .unwrap_or_default()
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M:%S");
        let prompt = format!(
            "现在必须提醒用户：{}。原定时间（本地时间）：{}。直接提醒，不要创建新的待办。",
            item.title, due
        );
        let turns = app.state::<ConversationState>();
        let generated = turns
            .reminder(async {
                tokio::time::timeout(
                    Duration::from_secs(12),
                    crate::conversation::draft_scheduled_message(app, "reminder_due", &prompt),
                )
                .await
                .unwrap_or_else(|_| Err("提醒生成超时".into()))
            })
            .await;
        let (message, error) = match generated {
            Ok(message) => (message, None),
            Err(ref e) => {
                log_info!("使用本地提醒文案：{e}");
                (
                    Message {
                        id: uuid::Uuid::new_v4().to_string(),
                        role: "assistant".into(),
                        content: format!("提醒：{}", item.title),
                        japanese_text: None,
                        emotion: Some("calm".into()),
                        trigger_type: "reminder_due".into(),
                        created_at: chrono::Utc::now().timestamp_millis(),
                        session: "main".into(),
                        quiz: None,
                    },
                    Some(e.clone()),
                )
            }
        };
        let delivered = {
            let mut conn = db_state.0.lock().await;
            db::deliver_reminder(&mut conn, &item, &message, error.as_deref())
                .map_err(|e| e.to_string())?
        };
        if !delivered {
            return Ok(());
        }
        publish(app, message);
        let _ = app.emit("todos-changed", ());
    }
    Ok(())
}

async fn tick(app: &AppHandle, retry_after: &mut i64) -> Result<(), String> {
    let now = chrono::Utc::now().timestamp_millis();
    let db_state = app.state::<DbState>();
    let study = app.state::<StudyState>();
    let turns = app.state::<ConversationState>();
    let (review_due, proactive_due, continuous) = {
        let mut conn = db_state.0.lock().await;
        let settings = db::get_settings(&conn).map_err(|e| e.to_string())?;
        let continuous = settings.study_enabled && settings.study_continuous_enabled;
        let pending = settings.study_enabled
            && db::has_pending_quiz(
                &conn,
                now,
                settings.study_quiz_ttl_seconds,
                study.started_at,
            )
            .map_err(|e| e.to_string())?;
        let review_due = if continuous {
            now >= *retry_after
                && !pending
                && !db::latest_quiz_created_at(&conn)
                    .map_err(|e| e.to_string())?
                    .is_some_and(|t| now.saturating_sub(t) < 30_000)
                && !db::enabled_group_all_mastered(&conn).map_err(|e| e.to_string())?
        } else {
            *retry_after = 0;
            Plan::review(&settings)
                .claim(&mut conn, now, pending)
                .map_err(|e| e.to_string())?
        };
        // 同时到点时仅发一条；隔离或等待作答时也不消耗主动搭话额度。
        let blocked = (settings.study_enabled && settings.study_isolated) || pending || review_due;
        let proactive_due = Plan::proactive(&settings)
            .claim(&mut conn, now, blocked)
            .map_err(|e| e.to_string())?;
        (review_due, proactive_due, continuous)
    };
    if review_due {
        let Ok(_flow) = study.flow.try_lock() else {
            return Ok(());
        };
        if continuous {
            *retry_after = now.saturating_add(30_000);
        }
        if let Some(Some(message)) = turns
            .background(crate::study_commands::generate_study_quiz_message(app))
            .await?
        {
            publish(app, message);
        }
    } else if proactive_due {
        if let Some(Some(message)) = turns.background(crate::companion::proactive(app)).await? {
            publish(app, message);
        }
    }
    Ok(())
}
