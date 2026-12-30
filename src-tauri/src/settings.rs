//! 设置的持久化对象、输入规范化、环境配置补全和 IPC 返回视图。
use crate::db::{self, DbState};
use crate::persona::{ROXY_NAME, ROXY_PERSONA};
use crate::{AsrEnvConfig, ModelConfig};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use tauri::{AppHandle, Emitter, Manager, State};

/// 头型是独立于服装、心情和动作的本地外观选项。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PetHead {
    #[default]
    Hat,
    Bare,
    Cat,
}

/// 编程联动中单个工具的文本配置（固定提示文本 + 语音文本）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ToolHookToolText {
    #[serde(default)]
    pub fixed_text: String,
    #[serde(default)]
    pub fixed_voice_text: String,
}

// 凭据仅从 IPC 接收；即使调用方忘记脱敏，序列化时也只发送空字符串。
fn hide_secret<S: serde::Serializer>(_: &str, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str("")
}

#[derive(Clone, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(skip_deserializing)]
    pub pet_name: String,
    #[serde(skip_deserializing)]
    pub persona: String,
    pub user_name: String,
    #[serde(skip_deserializing)]
    pub api_base_url: String,
    #[serde(skip_deserializing)]
    pub api_model: String,
    #[serde(skip_deserializing)]
    pub api_key_configured: bool,
    #[serde(skip_deserializing)]
    pub voice_output_enabled: bool,
    pub voice_output_mode: String,
    pub voice_vram_guard: bool,
    pub voice_pause_fullscreen: bool,
    pub voice_idle_minutes: u32,
    pub microphone_device_name: Option<String>,
    pub asr_app_id: String,
    #[serde(serialize_with = "hide_secret")]
    pub asr_api_key: String,
    #[serde(serialize_with = "hide_secret")]
    pub asr_api_secret: String,
    #[serde(skip_deserializing)]
    pub asr_configured: bool,
    pub proactive_enabled: bool,
    pub proactive_min_minutes: u32,
    pub proactive_max_minutes: u32,
    pub proactive_daily_limit: u32,
    pub memory_observer_enabled: bool,
    pub memory_observer_interval: u32,
    pub tool_hook_enabled: bool,
    pub tool_hook_mode: String,
    pub tool_hook_port: u32,
    /// 按工具独立存储的文本配置（JSON map 入库，key 为工具 id）。
    pub tool_hook_tool_texts: HashMap<String, ToolHookToolText>,
    pub tool_hook_include_last_message: bool,
    pub tool_hook_min_interval_minutes: u32,
    pub tool_hook_daily_limit: u32,
    pub tool_hook_debounce_seconds: u32,
    pub tool_hook_voice_enabled: bool,
    pub system_status_enabled: bool,
    pub taskbar_apps_enabled: bool,
    pub now_playing_enabled: bool,
    pub voice_input_mode: String,
    pub push_to_talk_shortcut: String,
    pub pet_show_on_fullscreen: bool,
    /// 桌宠当前服装 id（"default" 为默认服装，无表情差分的服装由前端回退到平静表情图）
    pub pet_outfit: String,
    #[serde(default)]
    pub pet_head: PetHead,
    /// 只控制 Q 版沿任务栏的自主移动，原地的表情与变身不受影响。
    #[serde(default = "auto_move_default")]
    pub pet_auto_move: bool,
    /// 联网搜索服务商："" 关闭 | "bocha" | "tavily"
    pub search_provider: String,
    #[serde(serialize_with = "hide_secret")]
    pub search_api_key: String,
    pub search_base_url: String,
    #[serde(skip_deserializing)]
    pub search_api_configured: bool,
    /// 后台代理最大工具调用轮数
    pub agent_max_tool_rounds: u32,
    /// 是否登录 Windows 后自动启动（默认关闭）。
    pub autostart_enabled: bool,
    /// 日语学习模式总开关（默认关闭）。
    pub study_enabled: bool,
    /// 学习会话是否与主会话隔离（默认开启）。
    pub study_isolated: bool,
    /// 主动复习出题开关（默认开启，需学习模式开启才生效）。
    pub study_review_enabled: bool,
    /// 主动复习间隔区间（分钟）。
    pub study_review_min_minutes: i64,
    pub study_review_max_minutes: i64,
    /// 每日主动复习出题上限。
    pub study_review_daily_limit: i64,
    /// 启用的题型（逗号分隔：meaning 释义 / spelling 拼写 / reading 读音，默认全部）。
    pub study_quiz_types: String,
    /// 持续出题模式：开启后不使用间隔复习，而是答完一题立即出下一题（默认关闭）。
    pub study_continuous_enabled: bool,
    /// 答题气泡显示时间（秒）：超时气泡消失后该题视为放弃（默认 60）。
    pub study_quiz_ttl_seconds: i64,
}

fn auto_move_default() -> bool {
    true
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            pet_name: crate::persona::ROXY_NAME.into(),
            persona: crate::persona::ROXY_PERSONA.into(),
            user_name: "你".into(),
            api_base_url: String::new(),
            api_model: String::new(),
            api_key_configured: false,
            voice_output_enabled: false,
            voice_output_mode: "disabled".into(),
            voice_vram_guard: true,
            voice_pause_fullscreen: false,
            voice_idle_minutes: 0,
            microphone_device_name: None,
            asr_app_id: String::new(),
            asr_api_key: String::new(),
            asr_api_secret: String::new(),
            asr_configured: false,
            proactive_enabled: false,
            proactive_min_minutes: 45,
            proactive_max_minutes: 120,
            proactive_daily_limit: 6,
            memory_observer_enabled: true,
            memory_observer_interval: 30,
            tool_hook_enabled: false,
            tool_hook_mode: "fixed".into(),
            tool_hook_port: 34125,
            tool_hook_tool_texts: HashMap::new(),
            tool_hook_include_last_message: true,
            tool_hook_min_interval_minutes: 10,
            tool_hook_daily_limit: 20,
            tool_hook_debounce_seconds: 0,
            tool_hook_voice_enabled: true,
            system_status_enabled: false,
            taskbar_apps_enabled: false,
            now_playing_enabled: false,
            voice_input_mode: "disabled".into(),
            push_to_talk_shortcut: String::new(),
            pet_show_on_fullscreen: true,
            pet_outfit: "default".into(),
            pet_head: PetHead::Hat,
            pet_auto_move: auto_move_default(),
            search_provider: String::new(),
            search_api_key: String::new(),
            search_base_url: String::new(),
            search_api_configured: false,
            agent_max_tool_rounds: 30,
            autostart_enabled: false,
            study_enabled: false,
            study_isolated: true,
            study_review_enabled: true,
            study_review_min_minutes: 30,
            study_review_max_minutes: 90,
            study_review_daily_limit: 8,
            study_quiz_types: "meaning,spelling,reading".into(),
            study_continuous_enabled: false,
            study_quiz_ttl_seconds: 60,
        }
    }
}

/// 清理按工具的固定文本配置：trim 文本、丢弃未知工具与两项皆空的条目。
fn sanitize_tool_hook_tool_texts(
    input: HashMap<String, ToolHookToolText>,
) -> HashMap<String, ToolHookToolText> {
    input
        .into_iter()
        .filter(|(tool, _)| crate::tool_hook_config::find_tool(tool).is_some())
        .map(|(tool, text)| {
            (
                tool,
                ToolHookToolText {
                    fixed_text: text.fixed_text.trim().to_string(),
                    fixed_voice_text: text.fixed_voice_text.trim().to_string(),
                },
            )
        })
        .filter(|(_, text)| !text.fixed_text.is_empty() || !text.fixed_voice_text.is_empty())
        .collect()
}

#[tauri::command]
pub async fn get_settings(
    db_state: State<'_, DbState>,
    model: State<'_, ModelConfig>,
    asr_env: State<'_, AsrEnvConfig>,
) -> Result<AppSettings, String> {
    let conn = db_state.0.lock().await;
    let settings = db::get_settings(&conn).map_err(|e| e.to_string())?;
    Ok(settings.for_ui(&model, &asr_env))
}

impl AppSettings {
    fn for_ui(mut self, model: &ModelConfig, asr: &AsrEnvConfig) -> Self {
        self.pet_name = ROXY_NAME.into();
        self.persona = ROXY_PERSONA.into();
        self.api_base_url = model.base_url.clone();
        self.api_model = model.model.clone();
        self.api_key_configured = !model.api_key.is_empty();
        self.asr_configured = asr.credentials(&self).is_complete();
        if self.asr_app_id.is_empty() {
            self.asr_app_id = asr.app_id.clone();
        }
        self.search_api_configured = !self.search_api_key.is_empty();
        self.asr_api_key.clear();
        self.asr_api_secret.clear();
        self.search_api_key.clear();
        self
    }

    fn proactive_schedule(&self) -> (bool, u32, u32, u32) {
        (
            self.proactive_enabled,
            self.proactive_min_minutes,
            self.proactive_max_minutes,
            self.proactive_daily_limit,
        )
    }

    fn study_schedule(&self) -> (bool, bool, bool, i64, i64, i64) {
        (
            self.study_enabled,
            self.study_review_enabled,
            self.study_continuous_enabled,
            self.study_review_min_minutes,
            self.study_review_max_minutes,
            self.study_review_daily_limit,
        )
    }
}

fn keep_if_blank(incoming: &str, previous: &str) -> String {
    if incoming.trim().is_empty() {
        previous.to_string()
    } else {
        incoming.trim().to_string()
    }
}

fn normalized(
    request: AppSettings,
    existing: &AppSettings,
    model: &ModelConfig,
) -> Result<AppSettings, String> {
    let asr_app_id = keep_if_blank(&request.asr_app_id, &existing.asr_app_id);
    let asr_api_key = keep_if_blank(&request.asr_api_key, &existing.asr_api_key);
    let asr_api_secret = keep_if_blank(&request.asr_api_secret, &existing.asr_api_secret);
    let search_provider = match request.search_provider.trim().to_ascii_lowercase().as_str() {
        "bocha" => "bocha",
        "tavily" => "tavily",
        _ => "",
    };
    let search_base_url = request.search_base_url.trim().trim_end_matches('/');
    if !search_provider.is_empty() {
        if !search_base_url.is_empty() {
            let url = url::Url::parse(search_base_url).map_err(|_| "请输入完整的搜索接口地址")?;
            if !matches!(url.scheme(), "http" | "https")
                || !url.has_host()
                || !url.username().is_empty()
                || url.password().is_some()
                || url.fragment().is_some()
            {
                return Err("搜索接口应为 HTTP 或 HTTPS 地址，请单独填写凭据".into());
            }
        }
        if !existing.search_api_key.is_empty()
            && request.search_api_key.trim().is_empty()
            && (search_provider != existing.search_provider
                || search_base_url != existing.search_base_url.trim_end_matches('/'))
        {
            return Err("搜索服务或接口地址已变更，请重新填写该服务的 API Key".into());
        }
    }
    let search_api_key = keep_if_blank(&request.search_api_key, &existing.search_api_key);
    let mut settings = AppSettings {
        pet_name: ROXY_NAME.into(),
        persona: ROXY_PERSONA.into(),
        user_name: request.user_name.trim().into(),
        api_base_url: model.base_url.clone(),
        api_model: model.model.clone(),
        api_key_configured: !model.api_key.is_empty(),
        voice_output_enabled: request.voice_output_mode == "gpt_sovits",
        voice_output_mode: match request.voice_output_mode.as_str() {
            "gpt_sovits" => request.voice_output_mode,
            _ => "disabled".into(),
        },
        voice_vram_guard: request.voice_vram_guard,
        voice_pause_fullscreen: request.voice_pause_fullscreen,
        voice_idle_minutes: request.voice_idle_minutes.min(1440),
        microphone_device_name: request
            .microphone_device_name
            .filter(|name| !name.trim().is_empty()),
        asr_app_id,
        asr_api_key,
        asr_api_secret,
        asr_configured: false,
        proactive_enabled: request.proactive_enabled,
        proactive_min_minutes: request.proactive_min_minutes.clamp(1, 10_080),
        proactive_max_minutes: request.proactive_max_minutes.clamp(1, 10_080),
        proactive_daily_limit: request.proactive_daily_limit.clamp(1, 100),
        memory_observer_enabled: request.memory_observer_enabled,
        memory_observer_interval: request.memory_observer_interval.clamp(2, 500),
        tool_hook_enabled: request.tool_hook_enabled,
        tool_hook_mode: if request.tool_hook_mode == "ai" {
            "ai".into()
        } else {
            "fixed".into()
        },
        tool_hook_port: request.tool_hook_port.clamp(1, 65535),
        tool_hook_tool_texts: sanitize_tool_hook_tool_texts(request.tool_hook_tool_texts),
        tool_hook_include_last_message: request.tool_hook_include_last_message,
        tool_hook_min_interval_minutes: request.tool_hook_min_interval_minutes.clamp(0, 10_080),
        tool_hook_daily_limit: request.tool_hook_daily_limit.clamp(0, 100),
        tool_hook_debounce_seconds: request.tool_hook_debounce_seconds.clamp(0, 3600),
        tool_hook_voice_enabled: request.tool_hook_voice_enabled,
        system_status_enabled: request.system_status_enabled,
        taskbar_apps_enabled: request.taskbar_apps_enabled,
        now_playing_enabled: request.now_playing_enabled,
        voice_input_mode: match request.voice_input_mode.as_str() {
            "continuous" | "push_to_talk" => request.voice_input_mode.clone(),
            _ => "disabled".into(),
        },
        push_to_talk_shortcut: request.push_to_talk_shortcut,
        pet_show_on_fullscreen: request.pet_show_on_fullscreen,
        pet_outfit: if request.pet_outfit.trim().is_empty() {
            "default".into()
        } else {
            request.pet_outfit.trim().into()
        },
        // 两个入口都用专用命令即时保存，过期的设置表单不能撤销刚刚在菜单中的选择。
        pet_head: existing.pet_head,
        pet_auto_move: request.pet_auto_move,
        search_provider: search_provider.into(),
        search_api_key,
        search_base_url: search_base_url.into(),
        search_api_configured: false,
        agent_max_tool_rounds: request.agent_max_tool_rounds.clamp(1, 100),
        autostart_enabled: request.autostart_enabled,
        study_enabled: request.study_enabled,
        study_isolated: request.study_isolated,
        study_review_enabled: request.study_review_enabled,
        study_review_min_minutes: request.study_review_min_minutes.clamp(1, 10_080),
        study_review_max_minutes: request.study_review_max_minutes.clamp(1, 10_080),
        study_review_daily_limit: request.study_review_daily_limit.clamp(1, 50),
        // 题型配置规范化：非法值剔除，全不合法时回退全部题型。
        study_quiz_types: crate::study::normalize_quiz_types(&request.study_quiz_types),
        study_continuous_enabled: request.study_continuous_enabled,
        study_quiz_ttl_seconds: request.study_quiz_ttl_seconds.clamp(5, 3600),
    };
    if settings.proactive_min_minutes > settings.proactive_max_minutes {
        return Err("主动消息最短间隔不能大于最长间隔".into());
    }
    // 复习区间 min > max 时把 max 抬到 min（宽容 clamp，不阻断保存）。
    if settings.study_review_min_minutes > settings.study_review_max_minutes {
        settings.study_review_max_minutes = settings.study_review_min_minutes;
    }
    Ok(settings)
}

/// 读取最新凭据、校验、写配置及重排任务在同一事务内完成。自启同步失败时回滚数据库。
fn persist(
    conn: &mut rusqlite::Connection,
    request: AppSettings,
    model: &ModelConfig,
    sync_autostart: impl Fn(bool) -> Result<(), String>,
) -> Result<AppSettings, String> {
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let existing = db::get_settings(&tx).map_err(|e| e.to_string())?;
    let settings = normalized(request, &existing, model)?;
    db::save_settings(&tx, &settings).map_err(|e| e.to_string())?;
    let now = chrono::Utc::now().timestamp_millis();
    if existing.proactive_schedule() != settings.proactive_schedule() {
        db::reset_proactive_schedule(&tx, &settings, now).map_err(|e| e.to_string())?;
    }
    if settings.study_enabled != existing.study_enabled
        || settings.study_isolated != existing.study_isolated
    {
        db::close_pending_quizzes(&tx).map_err(|e| e.to_string())?;
        crate::learning_store::reset_observation(&tx).map_err(|e| e.to_string())?;
    }
    if existing.study_schedule() != settings.study_schedule() {
        db::reset_study_schedule(&tx, &settings, now).map_err(|e| e.to_string())?;
    }
    // 切换自动整理时丢弃未消费的旧批次，关停期间的对话不得在重开后补录。
    if existing.memory_observer_enabled != settings.memory_observer_enabled {
        tx.execute(
            "UPDATE memory_observer_state SET last_message_rowid=COALESCE((SELECT MAX(rowid) FROM messages),0), updated_at=? WHERE id=1",
            [now],
        ).map_err(|e|e.to_string())?;
    }
    let changed = existing.autostart_enabled != settings.autostart_enabled;
    if changed {
        sync_autostart(settings.autostart_enabled)?;
    }
    if let Err(error) = tx.commit() {
        if changed {
            if let Err(e) = sync_autostart(existing.autostart_enabled) {
                log_error!("设置提交失败后恢复开机自启失败：{e}");
            }
        }
        return Err(error.to_string());
    }
    Ok(settings)
}

#[tauri::command]
pub async fn save_settings(
    app: AppHandle,
    db_state: State<'_, DbState>,
    model: State<'_, ModelConfig>,
    asr_env: State<'_, AsrEnvConfig>,
    request: AppSettings,
) -> Result<AppSettings, String> {
    let voice = app.state::<crate::audio::VoiceState>();
    let guard = voice.control.lock().await;
    let (previous, settings) = {
        let mut conn = db_state.0.lock().await;
        let old = db::get_settings(&conn).map_err(|e| e.to_string())?;
        let pending = crate::study_commands::pending_id(&conn);
        let saved = persist(&mut conn, request, &model, |enabled| {
            crate::sync_autostart_enabled(&app, enabled)
        })?;
        if old.study_enabled != saved.study_enabled || old.study_isolated != saved.study_isolated {
            crate::study_commands::notify_change(&app, &conn, pending);
        }
        (old, saved)
    };
    crate::voice_manager::configure(&app, (&settings).into());
    if crate::voice_commands::input_changed(&previous, &settings) {
        if let Err(error) = crate::voice_commands::apply(&app, &settings).await {
            crate::audio::emit(
                &app,
                "error",
                Some(format!("设置已保存，语音输入未启动：{error}")),
                None,
            );
        }
    }
    let _ = app.emit("voice-input-mode-changed", &settings.voice_input_mode);
    drop(guard);
    let _ = app.emit("proactive-enabled-changed", settings.proactive_enabled);
    let _ = app.emit("study-enabled-changed", settings.study_enabled);
    let _ = app.emit("study-quiz-ttl-changed", settings.study_quiz_ttl_seconds);
    let _ = app.emit("pet-outfit-changed", &settings.pet_outfit);
    if previous.pet_auto_move != settings.pet_auto_move {
        app.state::<crate::pet_interaction::PetInteractionState>()
            .set_auto_move(settings.pet_auto_move);
        let _ = app.emit_to("pet", "pet-auto-move-changed", settings.pet_auto_move);
    }
    crate::tool_hook::reconcile_server(&app).await;
    Ok(settings.for_ui(&model, &asr_env))
}

#[tauri::command]
pub async fn toggle_proactive_enabled(
    app: AppHandle,
    db_state: State<'_, DbState>,
) -> Result<bool, String> {
    let enabled = {
        let mut conn = db_state.0.lock().await;
        db::toggle_proactive_enabled(&mut conn).map_err(|e| e.to_string())?
    };
    let _ = app.emit("proactive-enabled-changed", enabled);
    Ok(enabled)
}

/// 右键菜单切换日语学习模式：即时生效，广播事件同步各窗口设置态。
#[tauri::command]
pub async fn toggle_study_enabled(
    app: AppHandle,
    db_state: State<'_, DbState>,
) -> Result<bool, String> {
    let enabled = {
        let mut conn = db_state.0.lock().await;
        let pending = crate::study_commands::pending_id(&conn);
        let enabled = db::toggle_study_enabled(&mut conn).map_err(|e| e.to_string())?;
        crate::study_commands::notify_change(&app, &conn, pending);
        enabled
    };
    let _ = app.emit("study-enabled-changed", enabled);
    Ok(enabled)
}

#[tauri::command]
pub async fn set_pet_outfit(
    app: AppHandle,
    db_state: State<'_, DbState>,
    outfit: String,
) -> Result<String, String> {
    let outfit = if outfit.trim().is_empty() {
        "default".to_string()
    } else {
        outfit.trim().to_string()
    };
    {
        let conn = db_state.0.lock().await;
        db::set_pet_outfit(&conn, &outfit).map_err(|e| e.to_string())?;
    }
    let _ = app.emit("pet-outfit-changed", outfit.clone());
    Ok(outfit)
}

#[tauri::command]
pub async fn set_pet_head(
    app: AppHandle,
    db_state: State<'_, DbState>,
    head: PetHead,
) -> Result<PetHead, String> {
    let conn = db_state.0.lock().await;
    crate::settings_store::set_pet_head(&conn, head).map_err(|e| e.to_string())?;
    let _ = app.emit("pet-head-changed", head);
    Ok(head)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_move_migrates_and_keeps_the_saved_choice_after_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("move.db");
        let conn = db::open(&path).unwrap();
        conn.execute_batch("ALTER TABLE app_settings DROP COLUMN pet_auto_move;")
            .unwrap();
        drop(conn);
        let mut conn = db::open(&path).unwrap();
        let mut form = db::get_settings(&conn).unwrap();
        assert!(form.pet_auto_move);
        form.pet_auto_move = false;
        let result = persist(&mut conn, form, &model(), |_| Ok(())).unwrap();
        assert!(!result.pet_auto_move);
        drop(conn);
        assert!(
            !db::get_settings(&db::open(&path).unwrap())
                .unwrap()
                .pet_auto_move
        );
    }

    #[test]
    fn head_selection_survives_upgrade_and_an_outdated_settings_form() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("head.db");
        let mut conn = db::open(&path).unwrap();
        conn.execute_batch("ALTER TABLE app_settings DROP COLUMN pet_head;")
            .unwrap();
        drop(conn);
        conn = db::open(&path).unwrap();
        let form = db::get_settings(&conn).unwrap();
        assert_eq!(form.pet_head, PetHead::Hat);
        for head in [PetHead::Bare, PetHead::Cat, PetHead::Hat, PetHead::Cat] {
            crate::settings_store::set_pet_head(&conn, head).unwrap();
            let saved = persist(&mut conn, form.clone(), &model(), |_| Ok(())).unwrap();
            assert_eq!(saved.pet_head, head);
            assert_eq!(saved.pet_outfit, form.pet_outfit);
        }
        assert!(serde_json::from_str::<PetHead>(r#""bird""#).is_err());
        assert!(conn
            .execute("UPDATE app_settings SET pet_head='bird'", [])
            .is_err());
        drop(conn);
        let loaded = db::get_settings(&db::open(&path).unwrap()).unwrap();
        assert_eq!(loaded.pet_head, PetHead::Cat);
        assert_eq!(serde_json::to_value(loaded).unwrap()["pet_head"], "cat");
    }

    fn model() -> ModelConfig {
        ModelConfig {
            api_key: "model-private".into(),
            base_url: "https://example.org".into(),
            model: "model".into(),
        }
    }

    #[test]
    fn ui_masks_all_secrets_and_env_keys_are_not_copied_into_storage() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = db::open(&dir.path().join("test.db")).unwrap();
        let stored = AppSettings {
            search_api_key: "search-private".into(),
            asr_api_secret: "asr-private".into(),
            ..Default::default()
        };
        db::save_settings(&conn, &stored).unwrap();
        let asr = AsrEnvConfig {
            app_id: "app".into(),
            api_key: "asr-key-private".into(),
            api_secret: String::new(),
        };
        let ui = stored.clone().for_ui(&model(), &asr);
        assert!(ui.search_api_configured && ui.asr_configured && ui.api_key_configured);
        assert!(!serde_json::to_string(&stored).unwrap().contains("-private"));
        let json = serde_json::to_string(&ui).unwrap();
        assert!(!json.contains("-private"));
        let request: AppSettings = serde_json::from_str(&json).unwrap();
        persist(&mut conn, request, &model(), |_| {
            panic!("未修改自启不应更新注册表")
        })
        .unwrap();
        let loaded = db::get_settings(&conn).unwrap();
        assert!(loaded.asr_api_key.is_empty());
        assert_eq!(loaded.asr_api_secret, "asr-private");
        assert_eq!(loaded.search_api_key, "search-private");
    }

    // 只用合成数据模拟旧版配置、记忆和会话，完整走一遍启动、设置回传、保存再重启。
    #[test]
    fn upgrade_and_ui_round_trip_keep_plain_local_credentials_and_history() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.db");
        let old = rusqlite::Connection::open(&path).unwrap();
        old.execute_batch(r#"
            CREATE TABLE app_settings(
                id INTEGER PRIMARY KEY, pet_name TEXT, persona TEXT, user_name TEXT,
                api_base_url TEXT, api_model TEXT, voice_output_enabled INTEGER,
                asr_app_id TEXT, asr_api_key TEXT, asr_api_secret TEXT,
                search_provider TEXT, search_api_key TEXT, qdrant_url TEXT,
                embedding_base_url TEXT, embedding_model TEXT,
                embedding_api_key TEXT, embedding_dimension INTEGER
            );
            INSERT INTO app_settings VALUES(
                1,'洛琪希','','小茂','','',0,'app','key-private','secret-private',
                'tavily','search-private','old','url','model','obsolete',256
            );
            CREATE TABLE messages(id TEXT PRIMARY KEY,role TEXT,content TEXT,trigger_type TEXT,created_at INTEGER);
            INSERT INTO messages VALUES('u1','user','我喜欢红茶','user_text',1);
            CREATE TABLE user_preference_summary(id INTEGER PRIMARY KEY, text TEXT, updated_at INTEGER);
            INSERT INTO user_preference_summary VALUES(1,'请简短回答',1);
            CREATE TABLE memories(id TEXT PRIMARY KEY,memory_type TEXT,text TEXT,status TEXT,updated_at INTEGER);
            INSERT INTO memories VALUES('m1','preference','喜欢红茶','active',1),('m2','preference','喜欢咖啡','deleted',2);
            CREATE TABLE mcp_servers(
                id INTEGER PRIMARY KEY, name TEXT, transport TEXT, command TEXT, args TEXT,
                env TEXT, url TEXT, headers TEXT, enabled INTEGER, created_at INTEGER, updated_at INTEGER
            );
            INSERT INTO mcp_servers VALUES(
                1,'demo','http','','','{}','https://example.org','{"Authorization":"mcp-private"}',0,1,1
            );
        "#).unwrap();
        drop(old);
        {
            let mut conn = db::open(&path).unwrap();
            let stored = db::get_settings(&conn).unwrap();
            let json = serde_json::to_string(&stored).unwrap();
            assert!(!json.contains("-private"));
            let mut ui: AppSettings = serde_json::from_str(&json).unwrap();
            ui.user_name = "小明".into();
            persist(&mut conn, ui, &model(), |_| panic!("自启设置未改动")).unwrap();
        }
        let conn = db::open(&path).unwrap();
        assert_eq!(db::get_settings(&conn).unwrap().user_name, "小明");
        let plaintext: String = conn
            .query_row(
                "SELECT asr_api_key||','||asr_api_secret||','||search_api_key||','||headers
             FROM app_settings CROSS JOIN mcp_servers WHERE app_settings.id=1 AND mcp_servers.id=1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            plaintext,
            r#"key-private,secret-private,search-private,{"Authorization":"mcp-private"}"#
        );
        assert_eq!(conn.query_row(
            "SELECT count(*) FROM pragma_table_info('app_settings') WHERE name LIKE 'embedding_%' OR name='qdrant_url'",
            [], |r| r.get::<_, i64>(0),
        ).unwrap(),0);
        let prefs = crate::memory_store::get(&conn, "preferences").unwrap();
        assert_eq!(prefs.body, "请简短回答\n- 喜欢红茶");
        assert_eq!(
            db::list_messages_by_session(&conn, "main", 10).unwrap()[0].content,
            "我喜欢红茶"
        );
    }

    #[test]
    fn search_secrets_cannot_follow_a_changed_service_or_address() {
        let previous = AppSettings {
            search_provider: "bocha".into(),
            search_api_key: "original".into(),
            ..Default::default()
        };
        let mut request = AppSettings {
            search_provider: "tavily".into(),
            ..Default::default()
        };
        assert!(normalized(request.clone(), &previous, &model()).is_err());
        request.search_provider = "bocha".into();
        request.search_base_url = "https://example.test/search".into();
        assert!(normalized(request.clone(), &previous, &model()).is_err());
        request.search_api_key = "new".into();
        assert_eq!(
            normalized(request.clone(), &previous, &model())
                .unwrap()
                .search_api_key,
            "new"
        );
        request.search_base_url = "file:///demo".into();
        assert!(normalized(request, &previous, &model()).is_err());
    }

    #[test]
    fn saves_voice_resource_preferences_without_enabling_voice() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = db::open(&dir.path().join("voice.db")).unwrap();
        let request = AppSettings {
            voice_vram_guard: false,
            voice_pause_fullscreen: true,
            voice_idle_minutes: 15,
            ..Default::default()
        };
        persist(&mut conn, request, &model(), |_| Ok(())).unwrap();
        let saved = db::get_settings(&conn).unwrap();
        assert!(!saved.voice_output_enabled);
        assert!(!saved.voice_vram_guard);
        assert!(saved.voice_pause_fullscreen);
        assert_eq!(saved.voice_idle_minutes, 15);
    }

    #[test]
    fn invalid_mode_and_bounds_are_normalized_before_persistence() {
        let input = AppSettings {
            voice_output_mode: "无效".into(),
            voice_idle_minutes: 2000,
            voice_input_mode: "无效".into(),
            study_review_min_minutes: 80,
            study_review_max_minutes: 1,
            study_quiz_ttl_seconds: -1,
            tool_hook_port: 90000,
            user_name: "  测试 ".into(),
            ..Default::default()
        };
        let mut saved = normalized(input, &AppSettings::default(), &model()).unwrap();
        assert_eq!(saved.voice_output_mode, "disabled");
        assert!(!saved.voice_output_enabled);
        assert_eq!(saved.voice_idle_minutes, 1440);
        assert_eq!(saved.voice_input_mode, "disabled");
        assert_eq!(saved.study_review_max_minutes, 80);
        assert_eq!(saved.study_quiz_ttl_seconds, 5);
        assert_eq!(saved.tool_hook_port, 65535);
        assert_eq!(saved.user_name, "测试");
        saved.proactive_max_minutes = 1;
        assert!(normalized(saved, &AppSettings::default(), &model()).is_err());
    }

    #[test]
    fn autostart_failure_rolls_back_settings_and_both_schedules() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = db::open(&dir.path().join("test.db")).unwrap();
        let request = AppSettings {
            study_enabled: true,
            proactive_enabled: true,
            autostart_enabled: true,
            ..Default::default()
        };
        assert!(persist(&mut conn, request, &model(), |_| Err(
            "模拟注册表失败".into()
        ))
        .is_err());
        let settings = db::get_settings(&conn).unwrap();
        assert!(
            !settings.autostart_enabled && !settings.proactive_enabled && !settings.study_enabled
        );
        let (p, s): (Option<i64>,Option<i64>) = conn.query_row(
            "SELECT next_proactive_at, next_review_at FROM scheduler_state, study_scheduler_state", [], |r| Ok((r.get(0)?,r.get(1)?))
        ).unwrap();
        assert_eq!((p, s), (None, None));
    }
}
