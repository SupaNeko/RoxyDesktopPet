//! 可选的本地日语语音输出。新消息取消旧的握手、合成请求和播放，文字链路不等待音频。
use crate::db::{self, DbState, Message};
use futures_util::StreamExt;
use std::{
    path::Path,
    sync::{Arc, Mutex, Weak},
};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{mpsc, watch};

#[derive(Default)]
pub struct VoiceOutputState {
    current: Mutex<Weak<Playback>>,
}

struct Playback {
    stopped: watch::Sender<bool>,
    sink: Mutex<Option<Weak<rodio::Sink>>>,
}

impl VoiceOutputState {
    fn begin(&self) -> Arc<Playback> {
        let playback = Arc::new(Playback {
            stopped: watch::channel(false).0,
            sink: Mutex::default(),
        });
        let old = std::mem::replace(
            &mut *self.current.lock().unwrap_or_else(|e| e.into_inner()),
            Arc::downgrade(&playback),
        )
        .upgrade();
        if let Some(old) = old {
            old.stop();
        }
        playback
    }

    pub fn busy(&self) -> bool {
        self.current
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .upgrade()
            .is_some_and(|playback| !playback.stale())
    }

    pub fn stop(&self) {
        let old =
            std::mem::take(&mut *self.current.lock().unwrap_or_else(|e| e.into_inner())).upgrade();
        if let Some(old) = old {
            old.stop();
        }
    }
}

impl Playback {
    fn stale(&self) -> bool {
        *self.stopped.borrow()
    }

    fn stop(&self) {
        self.stopped.send_replace(true);
        let old = self.sink.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(sink) = old.and_then(|s| s.upgrade()) {
            sink.stop();
        }
    }

    fn register(&self, sink: &Arc<rodio::Sink>) -> bool {
        let mut current = self.sink.lock().unwrap_or_else(|e| e.into_inner());
        if self.stale() {
            return false;
        }
        *current = Some(Arc::downgrade(sink));
        true
    }

    async fn run(
        &self,
        work: impl std::future::Future<Output = Result<(), String>>,
    ) -> Result<(), String> {
        let mut stop = self.stopped.subscribe();
        tokio::select! {
            biased;
            _=stop.wait_for(|value|*value)=>Ok(()),
            result=work=>result,
        }
    }
}

pub fn schedule(app: AppHandle, message: Message) {
    // 纯文字提醒没有朗读稿，不能中断正在合成或播放的语音。
    if message
        .japanese_text
        .as_deref()
        .map_or(true, |text| text.trim().is_empty())
    {
        return;
    }
    if !app
        .state::<crate::gpt_sovits::GptSoVitsState>()
        .manager
        .request()
    {
        return;
    }
    let playback = app.state::<VoiceOutputState>().begin();
    tauri::async_runtime::spawn(async move {
        if let Err(error) = playback
            .run(generate_and_play(&app, &message, &playback))
            .await
        {
            if !playback.stale()
                && app
                    .state::<crate::gpt_sovits::GptSoVitsState>()
                    .manager
                    .allowed()
            {
                playback.stop();
                log_warn!("语音输出失败（{}）：{error}", message.trigger_type);
                let _ = app.emit("voice-output-error", error);
            }
        }
    });
}

pub async fn test(app: &AppHandle, emotion: &str) -> Result<(), String> {
    if !app
        .state::<crate::gpt_sovits::GptSoVitsState>()
        .manager
        .request()
    {
        crate::gpt_sovits::check_bundle()?;
        return Err("当前已关闭或暂停语音输出，请在恢复后试听".into());
    }
    let message = Message {
        id: uuid::Uuid::new_v4().to_string(),
        role: "assistant".into(),
        content: "今天就到这里吧？".into(),
        japanese_text: Some("今日はここまでにしましょうか。".into()),
        emotion: Some(crate::reply::normalize_emotion(emotion)),
        trigger_type: "voice_test".into(),
        created_at: chrono::Utc::now().timestamp_millis(),
        session: "main".into(),
        quiz: None,
    };

    let playback = app.state::<VoiceOutputState>().begin();
    playback
        .run(generate_and_play(app, &message, &playback))
        .await
}

async fn generate_and_play(
    app: &AppHandle,
    message: &Message,
    playback: &Arc<Playback>,
) -> Result<(), String> {
    let db = app.state::<DbState>();
    let enabled = {
        let conn = db.0.lock().await;
        db::get_settings(&conn)
            .map_err(|e| e.to_string())?
            .voice_output_mode
            == "gpt_sovits"
    };
    if !enabled {
        return Ok(());
    }
    let cache = crate::data_dir().join("voice_cache");
    let output = cache.join(format!("{}.wav", message.id));
    gpt_sovits_tts(app, message, &output, playback).await
}

/// 请求本地语音流，允许离线验收直接检查响应而不打开扬声器。
pub(crate) async fn request_stream(
    runtime: &crate::gpt_sovits::GptSoVitsState,
    text: &str,
    emotion: &str,
) -> Result<reqwest::Response, String> {
    let references = crate::gpt_sovits::ensure(runtime).await?;
    log_info!("语音服务已就绪，合成 {} 字", text.chars().count());
    let reference = crate::voice_reference::select(&references, emotion)?;
    let response = crate::gpt_sovits::local_client()?
        .post(runtime.tts_url())
        .json(&serde_json::json!({
            "text": text, "text_lang": "ja", "ref_audio_path": reference.path,
            "prompt_text": reference.prompt_text, "prompt_lang": "ja",
            "text_split_method": "cut5", "batch_size": 1, "media_type": "wav",
            "streaming_mode": 2, "top_k": 15, "top_p": 1.0, "temperature": 1.0, "speed_factor": 1.0
        }))
        .send()
        .await
        .map_err(|_| "GPT-SoVITS 请求失败，请检查本地语音服务")?;
    if !response.status().is_success() {
        return Err(format!("GPT-SoVITS 请求失败（{}）", response.status()));
    }
    Ok(response)
}

/// GPT-SoVITS 流式合成：边合成边播放，结束后落盘缓存。
/// api_v2.py 在 streaming_mode 2/3 + media_type "wav" 下，先返回一个占位长度的
/// WAV 头，随后按合成进度返回裸 int16 PCM chunk；合成结束后用
/// normalize_streaming_wav_header 修正长度字段，保证缓存文件仍是合法 WAV。
async fn gpt_sovits_tts(
    app: &AppHandle,
    message: &Message,
    output: &Path,
    playback: &Arc<Playback>,
) -> Result<(), String> {
    let text = message
        .japanese_text
        .as_deref()
        .filter(|v| !v.trim().is_empty())
        .ok_or("GPT-SoVITS 消息缺少日文文本")?;
    let runtime = app.state::<crate::gpt_sovits::GptSoVitsState>();
    let response =
        request_stream(&runtime, text, message.emotion.as_deref().unwrap_or("calm")).await?;

    // 队列有界。被取消时发送端立即释放；阻塞播放器也会收到停止信号。
    let (tx, rx) = mpsc::channel(8);
    let task = playback.clone();
    let handle = app.clone();
    let id = message.id.clone();
    let player = tokio::task::spawn_blocking(move || {
        // 只报告首批音频入队和播放结束，不将麦克风活动或合成等待误当成桌宠说话。
        let notify = |playing: bool| {
            let _ = handle.emit_to(
                "pet",
                "pet-playback",
                serde_json::json!({ "id": id, "playing": playing }),
            );
        };
        let mut started = false;
        let result = play_pcm_stream(rx, &task, || {
            if !task.stale() {
                started = true;
                notify(true);
            }
        });
        if started {
            notify(false);
        }
        result
    });
    let mut bytes = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| "GPT-SoVITS 音频传输中断")?;
        if bytes.len() + chunk.len() > 32 * 1024 * 1024 {
            return Err("单条语音过长，已停止合成".into());
        }
        if tx.send(chunk.to_vec()).await.is_err() {
            break;
        }
        bytes.extend_from_slice(&chunk);
    }
    drop(tx);
    player.await.map_err(|_| "音频播放线程异常")??;
    // 设置页试听用固定句子，不产生没有关联消息的语音缓存。
    if playback.stale() || message.trigger_type == "voice_test" {
        return Ok(());
    }
    normalize_streaming_wav_header(&mut bytes)?;
    // 播放已经完成。缓存目录不可写时无需向用户报告朗读失败。
    if let Some(parent) = output.parent() {
        if std::fs::create_dir_all(parent)
            .and_then(|_| std::fs::write(output, &bytes))
            .is_err()
        {
            log_warn!("本次语音缓存未能写入");
        }
    }
    Ok(())
}

/// 消费 GPT-SoVITS 流式 WAV 字节流并实时播放（在阻塞线程中运行）。
/// 先解析 WAV 头拿采样率/声道，之后的裸 PCM 累积到预缓冲量才开始播，
/// 降低合成速度波动导致的断流卡顿。
fn play_pcm_stream(
    mut rx: mpsc::Receiver<Vec<u8>>,
    playback: &Playback,
    on_start: impl FnOnce(),
) -> Result<(), String> {
    const PREBUFFER_MS: usize = 300;
    let mut header_buf: Vec<u8> = Vec::new();
    let mut format: Option<(u32, u16)> = None; // (采样率, 声道数)
    let mut prebuffer_bytes = 0usize;
    let mut pending_pcm: Vec<u8> = Vec::new();
    let mut first_audio = Some(on_start);
    let mut output: Option<(rodio::OutputStream, std::sync::Arc<rodio::Sink>)> = None;

    while let Some(chunk) = rx.blocking_recv() {
        // 被新语音打断：立即停止播放并退出。
        if playback.stale() {
            if let Some((_, sink)) = &output {
                sink.stop();
            }
            return Ok(());
        }
        if format.is_none() {
            header_buf.extend_from_slice(&chunk);
            match parse_wav_stream_header(&header_buf) {
                Some((pcm_offset, sample_rate, channels)) => {
                    format = Some((sample_rate, channels));
                    prebuffer_bytes =
                        sample_rate as usize * channels as usize * 2 * PREBUFFER_MS / 1000;
                    pending_pcm.extend_from_slice(&header_buf[pcm_offset..]);
                    header_buf.clear();
                }
                None => {
                    if header_buf.len() > 4096 {
                        return Err(
                            "GPT-SoVITS 流式响应缺少有效 WAV 头（或不是 16-bit PCM）".into()
                        );
                    }
                    continue;
                }
            }
        } else {
            pending_pcm.extend_from_slice(&chunk);
        }
        let (sample_rate, channels) = format.expect("格式已解析");
        if output.is_none() && pending_pcm.len() >= prebuffer_bytes.max(1) {
            let stream_output = create_stream_output()?;
            if !playback.register(&stream_output.1) {
                return Ok(()); // 注册前已被打断
            }
            output = Some(stream_output);
        }
        if let Some((_, sink)) = &output {
            flush_pcm(sink, &mut pending_pcm, sample_rate, channels);
            if let Some(start) = first_audio.take() {
                start();
            }
        }
    }

    if playback.stale() {
        return Ok(());
    }
    // 通道关闭（合成结束）：音频太短不足预缓冲量也要播
    let (sample_rate, channels) = format.ok_or("GPT-SoVITS 未返回音频数据")?;
    if output.is_none() {
        let stream_output = create_stream_output()?;
        if !playback.register(&stream_output.1) {
            return Ok(());
        }
        output = Some(stream_output);
    }
    if let Some((_, sink)) = &output {
        flush_pcm(sink, &mut pending_pcm, sample_rate, channels);
        if let Some(start) = first_audio.filter(|_| !sink.empty()) {
            start();
        }
        // 等待播完，期间响应打断。
        while !sink.empty() {
            if playback.stale() {
                sink.stop();
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
    Ok(())
}

fn create_stream_output() -> Result<(rodio::OutputStream, std::sync::Arc<rodio::Sink>), String> {
    let (stream, handle) =
        rodio::OutputStream::try_default().map_err(|e| format!("打开音频输出失败：{e}"))?;
    let sink = rodio::Sink::try_new(&handle).map_err(|e| e.to_string())?;
    Ok((stream, std::sync::Arc::new(sink)))
}

/// 把 pending 中完整的 int16 样本推入 sink；保留末尾可能残缺的单个字节。
fn flush_pcm(sink: &rodio::Sink, pending: &mut Vec<u8>, sample_rate: u32, channels: u16) {
    let frame = usize::from(channels) * 2;
    let usable = pending.len() / frame * frame;
    if usable == 0 {
        return;
    }
    let samples: Vec<i16> = pending[..usable]
        .chunks_exact(2)
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    pending.drain(..usable);
    sink.append(rodio::buffer::SamplesBuffer::new(
        channels,
        sample_rate,
        samples,
    ));
}

/// 解析流式 WAV 头部，返回 (PCM 起始偏移, 采样率, 声道数)。
/// 头部字节尚不完整时返回 None，调用方继续累积。
pub(crate) fn parse_wav_stream_header(bytes: &[u8]) -> Option<(usize, u32, u16)> {
    if bytes.len() < 12 || !bytes.starts_with(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        return None;
    }
    let mut offset = 12usize;
    let mut channels = None;
    let mut sample_rate = None;
    let mut bits_per_sample = None;
    while offset + 8 <= bytes.len() {
        let chunk_id = &bytes[offset..offset + 4];
        let chunk_size =
            u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().ok()?) as usize;
        if chunk_id == b"fmt " {
            if chunk_size < 16 || offset + 8 + 16 > bytes.len() {
                return None;
            }
            let fmt = &bytes[offset + 8..];
            if u16::from_le_bytes([fmt[0], fmt[1]]) != 1 {
                return None;
            }
            channels = Some(u16::from_le_bytes([fmt[2], fmt[3]]));
            sample_rate = Some(u32::from_le_bytes([fmt[4], fmt[5], fmt[6], fmt[7]]));
            bits_per_sample = Some(u16::from_le_bytes([fmt[14], fmt[15]]));
        } else if chunk_id == b"data" {
            if bits_per_sample != Some(16) {
                return None; // 非 16-bit PCM 不支持，上层按无效头部报错
            }
            let (hz, count) = (sample_rate?, channels?);
            if !(8_000..=192_000).contains(&hz) || !(1..=2).contains(&count) {
                return None;
            }
            return Some((offset + 8, hz, count));
        }
        offset = offset.checked_add(8 + chunk_size + (chunk_size & 1))?;
    }
    None
}

fn normalize_streaming_wav_header(bytes: &mut [u8]) -> Result<(), String> {
    if bytes.len() < 12 || !bytes.starts_with(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        return Ok(());
    }
    let riff_size = u32::try_from(bytes.len().saturating_sub(8))
        .map_err(|_| "WAV 文件过大，无法写入 RIFF 长度".to_string())?;
    bytes[4..8].copy_from_slice(&riff_size.to_le_bytes());

    let mut offset = 12usize;
    while offset + 8 <= bytes.len() {
        let chunk_id = &bytes[offset..offset + 4];
        if chunk_id == b"data" {
            let data_size = u32::try_from(bytes.len().saturating_sub(offset + 8))
                .map_err(|_| "WAV 数据过大，无法写入 data 长度".to_string())?;
            bytes[offset + 4..offset + 8].copy_from_slice(&data_size.to_le_bytes());
            return Ok(());
        }
        let chunk_size = u32::from_le_bytes(
            bytes[offset + 4..offset + 8]
                .try_into()
                .map_err(|_| "WAV chunk 长度无效".to_string())?,
        ) as usize;
        offset = offset
            .checked_add(8 + chunk_size + (chunk_size & 1))
            .ok_or("WAV chunk 偏移溢出")?;
    }
    Err("WAV 文件缺少 data chunk".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn superseded_playback_cancels_before_or_during_a_request() {
        let state = VoiceOutputState::default();
        assert!(!state.busy());
        let first = state.begin();
        assert!(state.busy());
        let second = state.begin();
        let mut ran = false;
        first
            .run(async {
                ran = true;
                Ok(())
            })
            .await
            .unwrap();
        assert!(!ran);
        let work = second.run(async {
            state.stop();
            std::future::pending().await
        });
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(500), work)
                .await
                .unwrap()
                .is_ok()
        );
        assert!(second.stale());
        assert!(!state.busy());
        assert!(!state.begin().stale());
        assert!(!state.busy());
    }

    #[test]
    fn rejects_invalid_pcm_before_opening_the_device() {
        let wav=*b"RIFF\x24\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x00\x7D\0\0\0\xFA\0\0\x02\0\x10\0data\0\0\0\0";
        for (i, byte) in [(16, 8), (20, 3), (22, 0), (22, 8), (25, 0), (34, 8)] {
            let mut broken = wav;
            broken[i] = byte;
            assert_eq!(parse_wav_stream_header(&broken), None);
        }
    }
    #[test]
    fn repairs_streaming_wav_placeholder_lengths() {
        let mut wav = Vec::from(&b"RIFF\xFF\xFF\xFF\x7FWAVEfmt \x10\0\0\0\x01\0\x01\0\xC0\x5D\0\0\x80\xBB\0\0\x02\0\x10\0data\xFF\xFF\xFF\x7F\x01\0\x02\0"[..]);
        normalize_streaming_wav_header(&mut wav).unwrap();
        assert_eq!(u32::from_le_bytes(wav[4..8].try_into().unwrap()), 40);
        assert_eq!(u32::from_le_bytes(wav[40..44].try_into().unwrap()), 4);
    }

    // GPT-SoVITS api_v2.py 流式模式：Python wave 模块生成的标准 44 字节头
    // （32000Hz / 单声道 / 16-bit，data 长度为 0），后接裸 PCM chunk。
    #[test]
    fn parses_streaming_wav_header() {
        let header = b"RIFF\x24\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x00\x7D\0\0\0\xFA\0\0\x02\0\x10\0data\0\0\0\0";
        assert_eq!(parse_wav_stream_header(header), Some((44, 32000, 1)));
        // 头部不完整时返回 None
        assert_eq!(parse_wav_stream_header(&header[..20]), None);
        // 非 RIFF 返回 None
        assert_eq!(parse_wav_stream_header(b"not a wav file at all.."), None);
    }

    #[test]
    fn normalizes_gpt_sovits_streamed_wav() {
        let mut wav = Vec::from(
            &b"RIFF\x24\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x00\x7D\0\0\0\xFA\0\0\x02\0\x10\0data\0\0\0\0"[..],
        );
        wav.extend_from_slice(&[1, 0, 2, 0]);
        normalize_streaming_wav_header(&mut wav).unwrap();
        assert_eq!(u32::from_le_bytes(wav[4..8].try_into().unwrap()), 40);
        assert_eq!(u32::from_le_bytes(wav[40..44].try_into().unwrap()), 4);
    }
}
