use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde::Serialize;
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex as StdMutex,
    },
    thread,
};
use tauri::{AppHandle, Emitter};
use tokio::sync::Mutex;
use voice_activity_detector::VoiceActivityDetector;

const TARGET_RATE: u32 = 16_000;
const FRAME_SIZE: usize = 512;
const PRE_ROLL_FRAMES: usize = 10; // 320 ms
const START_FRAMES: usize = 6; // 192 ms
const END_FRAMES: usize = 29; // 928 ms
const MIN_SPEECH_FRAMES: usize = 13; // 416 ms
const MAX_FRAMES: usize = 938; // 约 30 秒
const START_THRESHOLD: f32 = 0.62;
const KEEP_THRESHOLD: f32 = 0.42;

const PUSH_MAX_SAMPLES: usize = TARGET_RATE as usize * 60;

#[derive(Default)]
pub struct VoiceState {
    /// 快捷键和命令统一经此锁切换输入方式，不在识别或模型请求期间持有。
    pub(crate) control: Mutex<()>,
    capture: Mutex<Option<Capture>>,
    processing: Arc<AtomicBool>,
}

type PushSamples = Arc<StdMutex<Vec<i16>>>;

/// 每次录音独享活动标记。旧流的错误和工作线程退出不会停止新流。
struct Capture {
    live: Arc<AtomicBool>,
    push: Option<PushSamples>,
    _stream: cpal::Stream,
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.live.store(false, Ordering::Release);
    }
}

impl VoiceState {
    pub async fn active(&self) -> bool {
        self.capture
            .lock()
            .await
            .as_ref()
            .is_some_and(|c| c.live.load(Ordering::Acquire))
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct VoiceStatus {
    pub state: String,
    pub detail: Option<String>,
    pub duration_ms: Option<u64>,
}

pub fn input_devices() -> Result<Vec<String>, String> {
    let host = cpal::default_host();
    let mut names: Vec<String> = host
        .input_devices()
        .map_err(|e| format!("无法枚举麦克风：{e}"))?
        .filter_map(|device| device.name().ok())
        .collect();
    names.sort();
    names.dedup();
    Ok(names)
}

struct Segmenter {
    pre_roll: VecDeque<Vec<i16>>,
    current: Vec<i16>,
    speaking: bool,
    start_count: usize,
    silence_count: usize,
    speech_frames: usize,
}

impl Segmenter {
    fn new() -> Self {
        Self {
            pre_roll: VecDeque::with_capacity(PRE_ROLL_FRAMES),
            current: vec![],
            speaking: false,
            start_count: 0,
            silence_count: 0,
            speech_frames: 0,
        }
    }
    fn push(&mut self, frame: Vec<i16>, probability: f32) -> Option<(Vec<i16>, bool)> {
        if !self.speaking {
            if self.pre_roll.len() == PRE_ROLL_FRAMES {
                self.pre_roll.pop_front();
            }
            self.pre_roll.push_back(frame);
            self.start_count = if probability >= START_THRESHOLD {
                self.start_count + 1
            } else {
                0
            };
            if self.start_count >= START_FRAMES {
                self.speaking = true;
                self.speech_frames = self.start_count;
                self.current = self.pre_roll.drain(..).flatten().collect();
                self.silence_count = 0;
            }
            return None;
        }
        self.current.extend_from_slice(&frame);
        if probability >= KEEP_THRESHOLD {
            self.speech_frames += 1;
            self.silence_count = 0;
        } else {
            self.silence_count += 1;
        }
        let forced = self.current.len() / FRAME_SIZE >= MAX_FRAMES;
        if self.silence_count >= END_FRAMES || forced {
            let valid = self.speech_frames >= MIN_SPEECH_FRAMES;
            let audio = std::mem::take(&mut self.current);
            self.speaking = false;
            self.start_count = 0;
            self.silence_count = 0;
            self.speech_frames = 0;
            self.pre_roll.clear();
            if valid {
                return Some((audio, forced));
            }
        }
        None
    }
}

pub(crate) fn emit(app: &AppHandle, state: &str, detail: Option<String>, duration_ms: Option<u64>) {
    let _ = app.emit(
        "voice-status",
        VoiceStatus {
            state: state.into(),
            detail,
            duration_ms,
        },
    );
}

/// 保留跨回调的采样相位，麦克风采样率低于目标时也保持录音时长正确。
struct Resampler {
    rate: u64,
    phase: u64,
}
impl Resampler {
    fn new(rate: u32) -> Self {
        Self {
            rate: u64::from(rate.max(1)),
            phase: 0,
        }
    }
    fn append(&mut self, chunk: &[f32], output: &mut Vec<i16>, limit: usize) {
        for &sample in chunk {
            if output.len() >= limit {
                return;
            }
            self.phase += u64::from(TARGET_RATE);
            while self.phase >= self.rate && output.len() < limit {
                self.phase -= self.rate;
                output.push((sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16);
            }
        }
    }
}

fn open_device(
    selected: Option<&str>,
) -> Result<(cpal::Device, cpal::SupportedStreamConfig), String> {
    let host = cpal::default_host();
    let device = if let Some(name) = selected.filter(|name| !name.trim().is_empty()) {
        host.input_devices()
            .map_err(|e| format!("无法枚举麦克风：{e}"))?
            .find(|device| device.name().ok().as_deref() == Some(name))
            .ok_or("已选择的麦克风不存在或已断开")?
    } else {
        host.default_input_device().ok_or("找不到系统默认麦克风")?
    };
    let config = device
        .default_input_config()
        .map_err(|e| format!("无法读取麦克风配置：{e}"))?;
    if config.channels() == 0 || config.sample_rate().0 == 0 {
        return Err("麦克风采样率或声道数无效".into());
    }
    Ok((device, config))
}

fn start_stream(
    app: AppHandle,
    device: cpal::Device,
    config: cpal::SupportedStreamConfig,
    mut accept: impl FnMut(Vec<f32>) + Send + 'static,
    live: Arc<AtomicBool>,
    push: Option<PushSamples>,
) -> Result<Capture, String> {
    let channels = config.channels() as usize;
    let stream_config = config.config();
    let alive = live.clone();
    let error = move |e| {
        if alive.swap(false, Ordering::AcqRel) {
            emit(&app, "error", Some(format!("麦克风流错误：{e}")), None);
        }
    };
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => device.build_input_stream(
            &stream_config,
            move |data: &[f32], _| accept(to_mono_f32(data, channels)),
            error,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_input_stream(
            &stream_config,
            move |data: &[i16], _| accept(to_mono_i16(data, channels)),
            error,
            None,
        ),
        cpal::SampleFormat::U16 => device.build_input_stream(
            &stream_config,
            move |data: &[u16], _| accept(to_mono_u16(data, channels)),
            error,
            None,
        ),
        format => return Err(format!("当前麦克风格式 {format:?} 尚不支持")),
    }
    .map_err(|e| format!("无法打开麦克风：{e}"))?;
    stream.play().map_err(|e| format!("无法启动麦克风：{e}"))?;
    Ok(Capture {
        live,
        push,
        _stream: stream,
    })
}

fn to_mono_f32(data: &[f32], channels: usize) -> Vec<f32> {
    if channels <= 1 {
        return data.to_vec();
    }
    data.chunks(channels)
        .map(|f| f.iter().sum::<f32>() / f.len() as f32)
        .collect()
}
fn to_mono_i16(data: &[i16], channels: usize) -> Vec<f32> {
    data.chunks(channels.max(1))
        .map(|f| f.iter().map(|&s| s as f32 / i16::MAX as f32).sum::<f32>() / f.len() as f32)
        .collect()
}
fn to_mono_u16(data: &[u16], channels: usize) -> Vec<f32> {
    data.chunks(channels.max(1))
        .map(|f| {
            f.iter()
                .map(|&s| (s as f32 / u16::MAX as f32) * 2.0 - 1.0)
                .sum::<f32>()
                / f.len() as f32
        })
        .collect()
}

struct Processing(Arc<AtomicBool>);
impl Processing {
    fn begin(flag: &Arc<AtomicBool>) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()?;
        Some(Self(flag.clone()))
    }
}
impl Drop for Processing {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn recognize(
    app: AppHandle,
    samples: Vec<i16>,
    credentials: crate::asr::XfyunCredentials,
    processing: &Arc<AtomicBool>,
    continuous: Option<Arc<AtomicBool>>,
) {
    let Some(guard) = Processing::begin(processing) else {
        // 持续监听时避免把合成语音再次当作输入。
        return;
    };
    let duration_ms = samples.len() as u64 * 1000 / TARGET_RATE as u64;
    emit(
        &app,
        "recognizing",
        Some("正在识别语音…".into()),
        Some(duration_ms),
    );
    tauri::async_runtime::spawn(async move {
        let _guard = guard;
        let result = crate::asr::transcribe(samples, credentials).await;
        // 关闭持续监听后未完成的听写不再进入主会话。
        if continuous
            .as_ref()
            .is_some_and(|live| !live.load(Ordering::Acquire))
        {
            return;
        }
        let reply = match result {
            Ok(text) => {
                let _ = app.emit_to("pet", "voice-transcript", ());
                emit(&app, "thinking", Some("正在回复".into()), Some(duration_ms));
                crate::conversation::process_voice_text(app.clone(), text).await
            }
            Err(e) => Err(e),
        };
        match reply {
            Ok(message) => {
                let _ = app.emit("assistant-message", message);
            }
            Err(error) => emit(&app, "error", Some(error), Some(duration_ms)),
        }
        match continuous {
            Some(live) if live.load(Ordering::Acquire) => {
                emit(&app, "listening", Some("等待下一句话".into()), None)
            }
            None => emit(&app, "disabled", None, None),
            _ => {}
        }
    });
}

pub async fn start(
    app: AppHandle,
    state: &VoiceState,
    selected: Option<&str>,
    credentials: crate::asr::XfyunCredentials,
) -> Result<(), String> {
    let mut capture = state.capture.lock().await;
    if capture
        .as_ref()
        .is_some_and(|c| c.live.load(Ordering::Acquire) && c.push.is_none())
    {
        return Ok(());
    }
    *capture = None;
    let (device, config) = open_device(selected)?;
    let device_name = device.name().unwrap_or_else(|_| "默认麦克风".into());
    let mut sampler = Resampler::new(config.sample_rate().0);
    let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<f32>>(64);
    let (ready, initialized) = tokio::sync::oneshot::channel();
    let live = Arc::new(AtomicBool::new(true));
    let active = live.clone();
    let processing = state.processing.clone();
    let worker_app = app.clone();
    thread::Builder::new()
        .name("roxydesktoppet-vad".into())
        .spawn(move || {
            let mut vad = match VoiceActivityDetector::builder()
                .sample_rate(TARGET_RATE as i64)
                .chunk_size(FRAME_SIZE)
                .build()
            {
                Ok(vad) => vad,
                Err(e) => {
                    let _ = ready.send(Err(format!("语音活动检测初始化失败：{e}")));
                    return;
                }
            };
            if ready.send(Ok(())).is_err() {
                return;
            }
            let mut segmenter = Segmenter::new();
            let mut pending = Vec::with_capacity(FRAME_SIZE * 2);
            while let Ok(chunk) = rx.recv() {
                if !active.load(Ordering::Acquire) {
                    break;
                }
                if processing.load(Ordering::Acquire) {
                    continue;
                }
                sampler.append(&chunk, &mut pending, usize::MAX);
                let consumed = pending.len() / FRAME_SIZE * FRAME_SIZE;
                for frame in pending[..consumed].chunks_exact(FRAME_SIZE) {
                    let frame = frame.to_vec();
                    let probability = vad.predict(frame.clone());
                    let was_speaking = segmenter.speaking;
                    if let Some((samples, _)) = segmenter.push(frame, probability) {
                        if active.load(Ordering::Acquire) {
                            recognize(
                                worker_app.clone(),
                                samples,
                                credentials.clone(),
                                &processing,
                                Some(active.clone()),
                            );
                        }
                        break;
                    }
                    if segmenter.speaking != was_speaking && active.load(Ordering::Acquire) {
                        emit(
                            &worker_app,
                            if segmenter.speaking {
                                "speaking"
                            } else {
                                "listening"
                            },
                            None,
                            None,
                        );
                    }
                }
                pending.drain(..consumed);
            }
        })
        .map_err(|e| format!("无法启动语音检测线程：{e}"))?;
    initialized.await.map_err(|_| "语音活动检测初始化中断")??;
    let stream = start_stream(
        app.clone(),
        device,
        config,
        move |mono| {
            let _ = tx.try_send(mono);
        },
        live,
        None,
    )?;
    *capture = Some(stream);
    emit(&app, "listening", Some(device_name), None);
    Ok(())
}

pub async fn start_push_to_talk(
    app: AppHandle,
    state: &VoiceState,
    selected: Option<&str>,
) -> Result<(), String> {
    let mut capture = state.capture.lock().await;
    if capture
        .as_ref()
        .is_some_and(|c| c.live.load(Ordering::Acquire))
    {
        return Ok(());
    }
    *capture = None;
    if state.processing.load(Ordering::Acquire) {
        return Err("上一句话还在处理，请稍后再说".into());
    }
    let (device, config) = open_device(selected)?;
    let mut sampler = Resampler::new(config.sample_rate().0);
    let samples = Arc::new(StdMutex::new(Vec::new()));
    let buffer = samples.clone();
    let live = Arc::new(AtomicBool::new(true));
    let stream = start_stream(
        app.clone(),
        device,
        config,
        move |mono| {
            if let Ok(mut output) = buffer.lock() {
                sampler.append(&mono, &mut output, PUSH_MAX_SAMPLES);
            }
        },
        live,
        Some(samples),
    )?;
    *capture = Some(stream);
    emit(
        &app,
        "speaking",
        Some("按键录音中，最多保留前 60 秒".into()),
        None,
    );
    Ok(())
}

pub async fn finish_push_to_talk(
    app: AppHandle,
    state: &VoiceState,
    credentials: crate::asr::XfyunCredentials,
) -> Result<(), String> {
    let samples = {
        let mut capture = state.capture.lock().await;
        let Some(samples) = capture.as_mut().and_then(|c| c.push.take()) else {
            return Ok(());
        };
        // 先关流再取出最后一块样本，任何错误都不能留下活动的麦克风。
        let live = capture
            .as_ref()
            .is_some_and(|c| c.live.load(Ordering::Acquire));
        *capture = None;
        if !live {
            return Ok(());
        }
        samples
    };
    let samples = samples
        .lock()
        .map(|mut values| std::mem::take(&mut *values))
        .map_err(|_| "无法读取按键录音")?;
    if samples.len() < TARGET_RATE as usize / 5 {
        emit(&app, "disabled", Some("录音时间太短".into()), None);
        return Ok(());
    }
    if !credentials.is_complete() {
        return Err("语音识别凭据不完整".into());
    }
    recognize(app, samples, credentials, &state.processing, None);
    Ok(())
}

pub async fn stop(app: &AppHandle, state: &VoiceState) {
    if state.capture.lock().await.take().is_some() {
        emit(app, "disabled", None, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn silero_model_initializes() {
        VoiceActivityDetector::builder()
            .sample_rate(TARGET_RATE as i64)
            .chunk_size(FRAME_SIZE)
            .build()
            .expect("Silero VAD 初始化失败");
    }
    #[test]
    fn short_noise_is_discarded() {
        let mut s = Segmenter::new();
        for _ in 0..START_FRAMES {
            s.push(vec![1; FRAME_SIZE], 0.9);
        }
        for _ in 0..END_FRAMES {
            assert!(s.push(vec![0; FRAME_SIZE], 0.0).is_none());
        }
    }
    #[test]
    fn valid_utterance_completes() {
        let mut s = Segmenter::new();
        for _ in 0..(MIN_SPEECH_FRAMES + 2) {
            s.push(vec![1; FRAME_SIZE], 0.9);
        }
        let mut out = None;
        for _ in 0..END_FRAMES {
            out = s.push(vec![0; FRAME_SIZE], 0.0).or(out);
        }
        assert!(out.is_some());
    }

    #[test]
    fn resampling_preserves_time_across_callbacks_and_caps_push_buffer() {
        let mut sampler = Resampler::new(48_000);
        let mut samples = vec![];
        sampler.append(&[0.5; 4], &mut samples, 4);
        sampler.append(&[1.0; 5], &mut samples, 4);
        assert_eq!(samples.len(), 3);
        sampler.append(&[1.0; 100], &mut samples, 4);
        assert_eq!(samples.len(), 4);
        let mut low = Resampler::new(8_000);
        let mut output = vec![];
        low.append(&[-2.0, 2.0], &mut output, 10);
        assert_eq!(output, [-32767, -32767, 32767, 32767]);
    }
    #[test]
    fn processing_releases_on_early_return() {
        let flag = Arc::new(AtomicBool::new(false));
        let first = Processing::begin(&flag).unwrap();
        assert!(Processing::begin(&flag).is_none());
        drop(first);
        assert!(Processing::begin(&flag).is_some());
    }
    #[test]
    fn channel_folding_handles_incomplete_frames() {
        assert_eq!(to_mono_f32(&[1.0, -1.0, 0.25], 2), [0.0, 0.25]);
        assert_eq!(to_mono_i16(&[i16::MAX, 0], 2), [0.5]);
        assert_eq!(to_mono_u16(&[u16::MAX, 0], 2), [0.0]);
    }
}
