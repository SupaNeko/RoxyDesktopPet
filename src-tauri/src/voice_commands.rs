//! 语音输入、快捷键和语音扩展命令。
use crate::db::{self, DbState};
use crate::{
    audio::{self, VoiceState},
    global_input::{self, GlobalInputState},
    settings::AppSettings,
    AsrEnvConfig,
};
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(serde::Serialize)]
pub struct VoiceRuntime {
    listening: bool,
    output: Option<crate::gpt_sovits::VoiceRuntimeStatus>,
}

/// 麦克风状态无需显卡检测，只有用户在语音页选择朗读时才探测扩展服务。
#[tauri::command]
pub async fn get_voice_runtime(
    voice: State<'_, VoiceState>,
    runtime: State<'_, crate::gpt_sovits::GptSoVitsState>,
    check_output: bool,
) -> Result<VoiceRuntime, String> {
    let output = if check_output {
        Some(crate::gpt_sovits::status(runtime.inner()).await)
    } else {
        None
    };
    Ok(VoiceRuntime {
        listening: voice.active().await,
        output,
    })
}

pub fn start_gpt_sovits(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let state = app.state::<crate::gpt_sovits::GptSoVitsState>();
        if let Err(error) = crate::gpt_sovits::ensure(state.inner()).await {
            log_error!("启动 GPT-SoVITS 失败： {error}");
        }
    });
}

#[tauri::command]
pub async fn test_voice_output(app: AppHandle, emotion: Option<String>) -> Result<(), String> {
    crate::voice_output::test(&app, emotion.as_deref().unwrap_or("calm")).await
}

async fn current(app: &AppHandle) -> Result<AppSettings, String> {
    let db_state = app.state::<DbState>();
    let conn = db_state.0.lock().await;
    db::get_settings(&conn).map_err(|e| e.to_string())
}

pub(crate) fn input_changed(a: &AppSettings, b: &AppSettings) -> bool {
    a.voice_input_mode != b.voice_input_mode
        || (b.voice_input_mode != "disabled"
            && (a.microphone_device_name != b.microphone_device_name
                || a.asr_app_id != b.asr_app_id
                || a.asr_api_key != b.asr_api_key
                || a.asr_api_secret != b.asr_api_secret
                || (b.voice_input_mode == "push_to_talk"
                    && a.push_to_talk_shortcut != b.push_to_talk_shortcut)))
}

fn shortcut(raw: &str) -> Vec<String> {
    serde_json::from_str::<global_input::CapturedBinding>(raw)
        .ok()
        .map(|b| b.tokens)
        .filter(|tokens| !tokens.is_empty() && tokens.len() <= 12)
        .unwrap_or_else(|| vec!["VK:119".into()])
}

// 调用方持有 control。只在模式或输入配置发生变化时重开设备。
pub(crate) async fn apply(app: &AppHandle, settings: &AppSettings) -> Result<(), String> {
    let voice = app.state::<VoiceState>();
    let input = app.state::<GlobalInputState>();
    let credentials = app.state::<AsrEnvConfig>().credentials(settings);
    audio::stop(app, &voice).await;
    global_input::set_binding(&input, Vec::new())?;
    if settings.voice_input_mode == "disabled" {
        return Ok(());
    }
    if !credentials.is_complete() {
        return Err("请先在设置或 .env 中配置完整的讯飞 ASR 凭据".into());
    }
    match settings.voice_input_mode.as_str() {
        "continuous" => {
            audio::start(
                app.clone(),
                &voice,
                settings.microphone_device_name.as_deref(),
                credentials,
            )
            .await
        }
        "push_to_talk" => {
            global_input::ensure_hooks();
            global_input::set_binding(&input, shortcut(&settings.push_to_talk_shortcut))?;
            Ok(())
        }
        _ => Err("语音输入方式无效".into()),
    }
}

pub async fn restore(app: &AppHandle) -> Result<(), String> {
    let voice = app.state::<VoiceState>();
    let _guard = voice.control.lock().await;
    let settings = current(app).await?;
    apply(app, &settings).await
}

#[tauri::command]
pub async fn set_voice_input_mode(app: AppHandle, mode: String) -> Result<String, String> {
    if !matches!(mode.as_str(), "disabled" | "continuous" | "push_to_talk") {
        return Err("语音输入方式无效".into());
    }
    let voice = app.state::<VoiceState>();
    let _guard = voice.control.lock().await;
    let old = current(&app).await?;
    let mut next = old.clone();
    next.voice_input_mode = mode.clone();
    let result = async {
        apply(&app, &next).await?;
        let db_state = app.state::<DbState>();
        let conn = db_state.0.lock().await;
        conn.execute(
            "UPDATE app_settings SET voice_input_mode=? WHERE id=1",
            [&mode],
        )
        .map_err(|e| e.to_string())?;
        Ok::<_, String>(())
    }
    .await;
    if let Err(error) = result {
        if let Err(e) = apply(&app, &old).await {
            log_warn!("恢复之前的输入设置失败：{e}");
        }
        return Err(error);
    }
    let _ = app.emit("voice-input-mode-changed", &mode);
    Ok(mode)
}

/// 全局钩子只投递按下和松开，单个消费者按顺序启停设备。听写和聊天另起任务，不阻塞松键。
pub fn start_key_worker(app: AppHandle) -> tokio::sync::mpsc::UnboundedSender<bool> {
    let (sender, mut queue) = tokio::sync::mpsc::unbounded_channel();
    tauri::async_runtime::spawn(async move {
        while let Some(down) = queue.recv().await {
            if let Err(e) = handle_key(&app, down).await {
                audio::emit(&app, "error", Some(e), None);
            }
        }
    });
    sender
}

async fn handle_key(app: &AppHandle, down: bool) -> Result<(), String> {
    let voice = app.state::<VoiceState>();
    let _guard = voice.control.lock().await;
    let settings = match current(app).await {
        Ok(s) => s,
        Err(error) => {
            if !down {
                audio::stop(app, &voice).await;
            }
            return Err(error);
        }
    };
    if settings.voice_input_mode != "push_to_talk" {
        return Ok(());
    }
    let credentials = app.state::<AsrEnvConfig>().credentials(&settings);
    if down {
        if !credentials.is_complete() {
            return Err("讯飞 ASR 凭据不完整".into());
        }
        audio::start_push_to_talk(
            app.clone(),
            &voice,
            settings.microphone_device_name.as_deref(),
        )
        .await
    } else {
        audio::finish_push_to_talk(app.clone(), &voice, credentials).await
    }
}

#[tauri::command]
pub fn begin_shortcut_capture(
    input: State<'_, crate::global_input::GlobalInputState>,
) -> Result<(), String> {
    crate::global_input::ensure_hooks();
    crate::global_input::begin_capture(input.inner())
}

#[tauri::command]
pub fn cancel_shortcut_capture(input: State<'_, crate::global_input::GlobalInputState>) {
    crate::global_input::cancel_capture(input.inner());
}

#[tauri::command]
pub async fn start_voice_listening(
    app: AppHandle,
    voice: State<'_, VoiceState>,
) -> Result<(), String> {
    let _guard = voice.control.lock().await;
    let settings = current(&app).await?;
    if settings.voice_input_mode != "continuous" {
        return Err("请先保存持续监听设置".into());
    }
    let credentials = app.state::<AsrEnvConfig>().credentials(&settings);
    if !credentials.is_complete() {
        return Err("讯飞 ASR 凭据不完整".into());
    }
    audio::start(
        app,
        &voice,
        settings.microphone_device_name.as_deref(),
        credentials,
    )
    .await
}

#[tauri::command]
pub async fn stop_voice_listening(
    app: AppHandle,
    voice: State<'_, VoiceState>,
) -> Result<(), String> {
    let _guard = voice.control.lock().await;
    audio::stop(&app, &voice).await;
    Ok(())
}

#[tauri::command]
pub fn list_microphone_devices() -> Result<Vec<String>, String> {
    crate::audio::input_devices()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unrelated_saves_do_not_restart_the_recorder() {
        let old = AppSettings {
            voice_input_mode: "continuous".into(),
            ..AppSettings::default()
        };
        let mut next = old.clone();
        next.proactive_enabled = true;
        next.push_to_talk_shortcut = "改按键".into();
        assert!(!input_changed(&old, &next));
        next.microphone_device_name = Some("新话筒".into());
        assert!(input_changed(&old, &next));
        assert!(input_changed(&old, &AppSettings::default()));
        assert_eq!(shortcut(""), ["VK:119"]);
        assert_eq!(
            shortcut(r#"{"tokens":["VK:120"],"label":"F9"}"#),
            ["VK:120"]
        );
    }
}
