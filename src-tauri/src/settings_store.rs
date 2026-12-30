//! 按列名读写同一组配置；显示状态由运行时推导，旧版本遗留列原样保留。
use crate::db::{self, AppSettings};
use crate::settings::PetHead;
use rusqlite::types::{FromSql, FromSqlResult, ToSql, ToSqlOutput, ValueRef};
use rusqlite::{params, Connection};

impl FromSql for PetHead {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        Ok(match value.as_str()? {
            "bare" => Self::Bare,
            "cat" => Self::Cat,
            _ => Self::Hat,
        })
    }
}

impl ToSql for PetHead {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::from(match self {
            Self::Hat => "hat",
            Self::Bare => "bare",
            Self::Cat => "cat",
        }))
    }
}

// 只有基础类型直接映射。JSON 字段在同一处显式编解码，字段顺序不影响已有数据库。
macro_rules! settings_columns {
    ($($field:ident),+ $(,)?) => {
        pub fn get_settings(conn: &Connection) -> rusqlite::Result<AppSettings> {
            let mut stmt = conn.prepare_cached(concat!(
                "SELECT ", $(stringify!($field), ",",)+ "tool_hook_tool_texts FROM app_settings WHERE id=1"
            ))?;
            stmt.query_row([], |row| {
                let raw: String = row.get("tool_hook_tool_texts")?;
                Ok(AppSettings {
                    $($field: row.get(stringify!($field))?,)+
                    tool_hook_tool_texts: serde_json::from_str(&raw).unwrap_or_default(),
                    api_key_configured: false,
                    asr_configured: false,
                    search_api_configured: false,
                })
            })
        }

        pub fn save_settings(conn: &Connection, settings: &AppSettings) -> rusqlite::Result<()> {
            let texts = serde_json::to_string(&settings.tool_hook_tool_texts)
                .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
            let mut stmt = conn.prepare_cached(concat!(
                "UPDATE app_settings SET ", $(stringify!($field), "=?,",)+ "tool_hook_tool_texts=? WHERE id=1"
            ))?;
            let changed = stmt.execute(params![$(settings.$field,)+ texts])?;
            if changed != 1 { return Err(rusqlite::Error::QueryReturnedNoRows); }
            Ok(())
        }
    }
}

settings_columns!(
    pet_name,
    persona,
    user_name,
    api_base_url,
    api_model,
    voice_output_enabled,
    voice_output_mode,
    voice_vram_guard,
    voice_pause_fullscreen,
    voice_idle_minutes,
    microphone_device_name,
    asr_app_id,
    asr_api_key,
    asr_api_secret,
    proactive_enabled,
    proactive_min_minutes,
    proactive_max_minutes,
    proactive_daily_limit,
    memory_observer_enabled,
    memory_observer_interval,
    tool_hook_enabled,
    tool_hook_mode,
    tool_hook_port,
    tool_hook_include_last_message,
    tool_hook_min_interval_minutes,
    tool_hook_daily_limit,
    tool_hook_debounce_seconds,
    tool_hook_voice_enabled,
    system_status_enabled,
    taskbar_apps_enabled,
    now_playing_enabled,
    voice_input_mode,
    push_to_talk_shortcut,
    pet_show_on_fullscreen,
    pet_outfit,
    pet_head,
    pet_auto_move,
    search_provider,
    search_api_key,
    search_base_url,
    agent_max_tool_rounds,
    autostart_enabled,
    study_enabled,
    study_isolated,
    study_review_enabled,
    study_review_min_minutes,
    study_review_max_minutes,
    study_review_daily_limit,
    study_quiz_types,
    study_continuous_enabled,
    study_quiz_ttl_seconds,
);

pub fn toggle_proactive_enabled(conn: &mut Connection) -> rusqlite::Result<bool> {
    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE app_settings SET proactive_enabled=NOT proactive_enabled WHERE id=1",
        [],
    )?;
    let settings = get_settings(&tx)?;
    db::reset_proactive_schedule(&tx, &settings, chrono::Utc::now().timestamp_millis())?;
    tx.commit()?;
    Ok(settings.proactive_enabled)
}

pub fn toggle_study_enabled(conn: &mut Connection) -> rusqlite::Result<bool> {
    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE app_settings SET study_enabled=NOT study_enabled WHERE id=1",
        [],
    )?;
    let settings = get_settings(&tx)?;
    db::close_pending_quizzes(&tx)?;
    crate::learning_store::reset_observation(&tx)?;
    db::reset_study_schedule(&tx, &settings, chrono::Utc::now().timestamp_millis())?;
    tx.commit()?;
    Ok(settings.study_enabled)
}

/// 单独更新桌宠当前服装，供右键菜单即时切换使用（避免整份设置回写互相覆盖）。
pub fn set_pet_outfit(conn: &Connection, outfit: &str) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE app_settings SET pet_outfit=? WHERE id=1",
        params![outfit],
    )?;
    Ok(())
}

pub fn set_pet_head(conn: &Connection, head: PetHead) -> rusqlite::Result<()> {
    let changed = conn.execute("UPDATE app_settings SET pet_head=? WHERE id=1", [head])?;
    if changed != 1 {
        return Err(rusqlite::Error::QueryReturnedNoRows);
    }
    Ok(())
}
