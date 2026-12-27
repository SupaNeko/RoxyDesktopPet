//! 语音输出的显存保护、全屏暂停与空闲回收。只改变运行态，绝不回写用户的语音开关。
use crate::gpt_sovits::{self, GptSoVitsState};
use crate::settings::AppSettings;
use crate::voice_output::VoiceOutputState;
use crate::voice_vram::{Memory, Probe};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tokio::sync::watch;

const RECOVERY: Duration = Duration::from_secs(20);
const MAX_SAMPLE_GAP: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Policy {
    enabled: bool,
    guard: bool,
    fullscreen: bool,
    idle_minutes: u32,
}

impl From<&AppSettings> for Policy {
    fn from(settings: &AppSettings) -> Self {
        Self {
            enabled: settings.voice_output_mode == "gpt_sovits",
            guard: settings.voice_vram_guard,
            fullscreen: settings.voice_pause_fullscreen,
            idle_minutes: settings.voice_idle_minutes,
        }
    }
}

#[derive(Clone, Copy)]
struct Demand {
    policy: Policy,
    last_use: Instant,
    closing: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Off,
    Checking,
    Active,
    Vram,
    Fullscreen,
    Idle,
}

impl Mode {
    fn blocked(self, policy: Policy) -> bool {
        (self == Self::Vram && policy.guard) || (self == Self::Fullscreen && policy.fullscreen)
    }

    fn description(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Off | Self::Active => None,
            Self::Checking => Some(("checking", "正在检查可用显存，文字聊天不受影响。")),
            Self::Vram => Some(("paused_vram", "已暂停朗读，文字聊天和语音输入仍可使用。")),
            Self::Fullscreen => Some((
                "paused_fullscreen",
                "全屏暂停中，退出全屏且资源稳定 20 秒后自动加载。",
            )),
            Self::Idle => Some(("idle", "空闲休眠中，下一次聊天或试听时自动加载。")),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Reading {
    #[default]
    Pending,
    Valid(Memory),
    Unavailable,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    mode: Mode,
    reading: Reading,
    safe_since: Option<Instant>,
    // 即使暂停和恢复都发生在同一次任务调度前，也不能让旧的预热任务通过。
    generation: u64,
}

impl Snapshot {
    pub fn pause(self) -> Option<(&'static str, String)> {
        let (status, detail) = self.mode.description()?;
        let message = if let Some(since) = self.safe_since {
            let seconds = RECOVERY
                .as_secs()
                .saturating_sub(since.elapsed().as_secs())
                .max(1);
            format!("正在确认资源是否稳定，预计约 {seconds} 秒后开始加载语音。")
        } else if self.memory().is_some_and(|m| m.total_mib < m.resume_mib) {
            "显存总量低于恢复所需容量，保护开启时不会自动加载。".into()
        } else {
            detail.to_string()
        };
        Some((status, message))
    }

    pub fn memory(self) -> Option<Memory> {
        match self.reading {
            Reading::Valid(memory) => Some(memory),
            _ => None,
        }
    }

    pub fn unavailable(self) -> bool {
        self.reading == Reading::Unavailable
    }
}

/// 策略计算不访问硬件、数据库或进程。只有新的有效样本能确认显存压力和恢复。
#[derive(Default)]
struct Controller {
    view: Snapshot,
    last_sample: Option<Instant>,
    low_since: Option<Instant>,
    active_since: Option<Instant>,
}

impl Controller {
    fn update(
        &mut self,
        demand: Demand,
        reading: Option<Reading>,
        fullscreen: bool,
        busy: bool,
        now: Instant,
    ) -> Snapshot {
        let next = self.decide(demand, reading, fullscreen, busy, now);
        if self.view.mode != next {
            self.view.generation += 1;
            self.view.mode = next;
            self.active_since = (next == Mode::Active).then_some(now);
            self.view.safe_since = None;
            self.low_since = None;
        }
        if matches!(next, Mode::Off | Mode::Idle) || !demand.policy.guard {
            self.view.reading = Reading::Pending;
            self.last_sample = None;
            self.low_since = None;
        }
        self.view
    }

    fn decide(
        &mut self,
        demand: Demand,
        reading: Option<Reading>,
        fullscreen: bool,
        busy: bool,
        now: Instant,
    ) -> Mode {
        let policy = demand.policy;
        let previous = self.view.mode;
        if !policy.enabled || demand.closing {
            return Mode::Off;
        }
        // 游戏期间不累计空闲时长，退出游戏后即使没发新消息也会自动重新加载。
        if busy {
            self.active_since = Some(now);
        }
        let last_use = self
            .active_since
            .unwrap_or(demand.last_use)
            .max(demand.last_use);
        if matches!(previous, Mode::Active | Mode::Idle)
            && policy.idle_minutes > 0
            && !busy
            && now.duration_since(last_use)
                >= Duration::from_secs(u64::from(policy.idle_minutes) * 60)
        {
            return Mode::Idle;
        }
        if let Some(reading) = reading {
            self.view.reading = reading;
            if !matches!(reading, Reading::Valid(_))
                || self
                    .last_sample
                    .is_some_and(|at| now.duration_since(at) > MAX_SAMPLE_GAP)
            {
                self.low_since = None;
                self.view.safe_since = None;
            }
            self.last_sample = Some(now);
        }
        if policy.fullscreen && fullscreen {
            self.view.safe_since = None;
            return Mode::Fullscreen;
        }
        let recovering = previous.blocked(policy);
        if policy.guard {
            match self.view.reading {
                Reading::Pending if previous == Mode::Active => return Mode::Active,
                Reading::Pending => return Mode::Checking,
                // 采样故障不打断正常服务，已经暂停时不能把未知值当作足够的显存。
                Reading::Unavailable if recovering => return Mode::Vram,
                Reading::Unavailable => {}
                Reading::Valid(memory) if previous == Mode::Active => {
                    if memory.free_mib > memory.pause_mib {
                        self.low_since = None;
                    } else if reading.is_some() {
                        let since = *self.low_since.get_or_insert(now);
                        if memory.free_mib <= (memory.pause_mib / 2).min(768)
                            || now.duration_since(since) >= Duration::from_millis(1500)
                        {
                            return Mode::Vram;
                        }
                    }
                }
                Reading::Valid(memory) if memory.free_mib < memory.resume_mib => {
                    self.view.safe_since = None;
                    return Mode::Vram;
                }
                Reading::Valid(_) => {}
            }
        }
        if recovering {
            if policy.guard && reading.is_none() {
                return previous;
            }
            let since = *self.view.safe_since.get_or_insert(now);
            if now.duration_since(since) < RECOVERY {
                return previous;
            }
        }
        Mode::Active
    }
}

pub struct VoiceManager {
    demand: watch::Sender<Demand>,
    view: watch::Sender<Snapshot>,
}

impl Default for VoiceManager {
    fn default() -> Self {
        Self {
            demand: watch::channel(Demand {
                policy: Policy::default(),
                last_use: Instant::now(),
                closing: false,
            })
            .0,
            view: watch::channel(Snapshot::default()).0,
        }
    }
}

impl VoiceManager {
    pub fn snapshot(&self) -> Snapshot {
        *self.view.borrow()
    }

    pub fn allowed(&self) -> bool {
        let request = *self.demand.borrow();
        !request.closing && request.policy.enabled && !self.snapshot().mode.blocked(request.policy)
    }

    pub fn request(&self) -> bool {
        if !self.allowed() {
            return false;
        }
        self.demand
            .send_modify(|request| request.last_use = Instant::now());
        true
    }

    pub async fn close(&self) {
        self.demand.send_modify(|request| request.closing = true);
        self.view.send_modify(|view| {
            view.mode = Mode::Off;
            view.generation += 1;
        });
        // 监控循环退出时先丢弃探针，再释放唯一的请求接收端。
        let _ = tokio::time::timeout(Duration::from_secs(3), self.demand.closed()).await;
    }

    /// 初次检查与空闲唤醒可以等，游戏中发出的旧句子不排队。取消覆盖排锁、CUDA 自检和预热。
    pub async fn while_active<T>(
        &self,
        work: impl std::future::Future<Output = Result<T, String>>,
    ) -> Result<T, String> {
        let mut changes = self.view.subscribe();
        let stopped = "语音输出已暂停";
        if !self.allowed() {
            return Err(stopped.into());
        }
        let admission = changes.wait_for(|view| {
            let request = *self.demand.borrow();
            request.closing
                || !request.policy.enabled
                || view.mode == Mode::Active
                || view.mode.blocked(request.policy)
        });
        let ready = *tokio::time::timeout(Duration::from_secs(10), admission)
            .await
            .map_err(|_| "等待语音资源检查超时")?
            .map_err(|_| stopped)?;
        if ready.mode != Mode::Active || !self.allowed() {
            return Err(stopped.into());
        }
        tokio::select! {
            biased;
            _ = changes.wait_for(|view| view.generation != ready.generation) => Err(stopped.into()),
            result = work => result,
        }
    }
}

pub fn configure(app: &AppHandle, mut policy: Policy) {
    // 未安装扩展时不常驻探针。解压后再次保存或点击“保存并试听”即可重新检查。
    policy.enabled = policy.enabled && gpt_sovits::check_bundle().is_ok();
    let state = app.state::<GptSoVitsState>();
    let changed = state.manager.demand.send_if_modified(|request| {
        if request.closing || request.policy == policy {
            return false;
        }
        if !request.policy.enabled {
            request.last_use = Instant::now();
        }
        request.policy = policy;
        true
    });
    if changed && !policy.enabled {
        app.state::<VoiceOutputState>().stop();
    }
}

pub fn wants_speech(app: &AppHandle, settings: &AppSettings) -> bool {
    settings.voice_output_mode == "gpt_sovits" && app.state::<GptSoVitsState>().manager.allowed()
}

/// 公布新状态后再回收，避免正在等待启动锁的请求把服务拉起。只在进入可用态时预热一次。
async fn apply(state: &GptSoVitsState, output: &VoiceOutputState, next: Snapshot) -> bool {
    let previous = state.manager.snapshot();
    if previous == next {
        return false;
    }
    state.manager.view.send_replace(next);
    if previous.mode == next.mode {
        return false;
    }
    if next.mode == Mode::Active {
        return true;
    }
    if matches!(previous.mode, Mode::Active | Mode::Checking) {
        output.stop();
        gpt_sovits::release(state).await;
    }
    false
}

pub fn start(app: AppHandle, policy: Policy) {
    configure(&app, policy);
    tauri::async_runtime::spawn(async move {
        let state = app.state::<GptSoVitsState>();
        let output = app.state::<VoiceOutputState>();
        let mut requests = state.manager.demand.subscribe();
        let mut controller = Controller::default();
        let mut probe = Probe::default();
        let mut reading = None;
        loop {
            let demand = *requests.borrow_and_update();
            if demand.closing {
                break;
            }
            let policy = demand.policy;
            let fullscreen = policy.enabled
                && policy.fullscreen
                && crate::fullscreen_watch::fullscreen_on_pet_monitor(&app);
            let view = controller.update(
                demand,
                reading.take(),
                fullscreen,
                output.busy(),
                Instant::now(),
            );
            let monitoring = policy.guard && !matches!(view.mode, Mode::Off | Mode::Idle);
            if !monitoring {
                probe = Probe::default();
            }
            if apply(&state, &output, view).await {
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    let state = handle.state::<GptSoVitsState>();
                    let _ = gpt_sovits::ensure(&state).await;
                });
            }
            tokio::select! {
                _ = requests.changed() => {}
                value = probe.next(), if monitoring => {
                    reading = Some(value.map(Reading::Valid).unwrap_or(Reading::Unavailable));
                }
                _ = tokio::time::sleep(Duration::from_secs(2)),
                    if policy.enabled && (policy.fullscreen || policy.idle_minutes > 0) && view.mode != Mode::Idle => {}
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Simulation {
        start: Instant,
        controller: Controller,
        request: Demand,
        full: bool,
        busy: bool,
    }

    impl Simulation {
        fn new() -> Self {
            let start = Instant::now();
            Self {
                start,
                controller: Controller::default(),
                request: Demand {
                    policy: Policy {
                        enabled: true,
                        guard: true,
                        ..Default::default()
                    },
                    last_use: start,
                    closing: false,
                },
                full: false,
                busy: false,
            }
        }

        fn event(&mut self, seconds: u64, reading: Option<Reading>) -> Mode {
            self.controller
                .update(
                    self.request,
                    reading,
                    self.full,
                    self.busy,
                    self.start + Duration::from_secs(seconds),
                )
                .mode
        }

        fn sample(&mut self, seconds: u64, free_mib: u32) -> Mode {
            self.event(
                seconds,
                Some(Reading::Valid(Memory {
                    total_mib: 16376,
                    free_mib,
                    pause_mib: 2048,
                    resume_mib: 5120,
                })),
            )
        }
    }

    #[test]
    fn cold_start_needs_headroom_and_releasing_our_own_memory_cannot_restart_us() {
        let mut s = Simulation::new();
        assert_eq!(s.event(0, None), Mode::Checking);
        assert_eq!(s.sample(1, 4500), Mode::Vram);
        for t in (3..=25).step_by(2) {
            assert_eq!(s.sample(t, 4100), Mode::Vram);
        }
        for t in (27..47).step_by(2) {
            assert_eq!(s.sample(t, 5120), Mode::Vram);
        }
        assert_eq!(s.sample(47, 5120), Mode::Active);
        assert_eq!(s.sample(49, 2900), Mode::Active);
    }

    #[test]
    fn pressure_needs_two_real_samples_unless_critical() {
        let mut s = Simulation::new();
        assert_eq!(s.sample(0, 8000), Mode::Active);
        assert_eq!(s.sample(2, 2048), Mode::Active);
        assert_eq!(s.event(4, None), Mode::Active);
        assert_eq!(s.sample(4, 2400), Mode::Active);
        s.busy = true;
        assert_eq!(s.sample(6, 1500), Mode::Active);
        assert_eq!(s.sample(8, 1400), Mode::Vram);
        let mut s = Simulation::new();
        assert_eq!(s.sample(0, 9000), Mode::Active);
        assert_eq!(s.sample(2, 450), Mode::Vram);
    }

    #[test]
    fn recovery_requires_continuous_fresh_samples_even_after_sleep_or_probe_failure() {
        let mut s = Simulation::new();
        assert_eq!(s.event(0, Some(Reading::Unavailable)), Mode::Active);
        assert!(s.controller.view.unavailable());
        assert_eq!(s.sample(2, 200), Mode::Vram);
        assert_eq!(s.sample(4, 8000), Mode::Vram);
        assert_eq!(s.sample(34, 8000), Mode::Vram);
        assert_eq!(s.event(36, Some(Reading::Unavailable)), Mode::Vram);
        for t in (38..58).step_by(2) {
            assert_eq!(s.sample(t, 7000), Mode::Vram);
        }
        assert_eq!(s.sample(58, 5119), Mode::Vram);
        for t in (60..80).step_by(2) {
            assert_eq!(s.sample(t, 7000), Mode::Vram);
        }
        assert_eq!(s.sample(80, 7000), Mode::Active);
    }

    #[test]
    fn fullscreen_is_opt_in_and_long_games_do_not_consume_the_idle_budget() {
        let mut s = Simulation::new();
        s.request.policy.idle_minutes = 1;
        s.full = true;
        assert_eq!(s.sample(0, 6500), Mode::Active);
        s.request.policy.fullscreen = true;
        assert_eq!(s.sample(2, 6500), Mode::Fullscreen);
        s.full = false;
        assert_eq!(s.sample(200, 3000), Mode::Vram);
        for t in (202..222).step_by(2) {
            assert_eq!(s.sample(t, 7000), Mode::Vram);
        }
        assert_eq!(s.sample(222, 7000), Mode::Active);
        assert_eq!(s.sample(224, 4500), Mode::Active);
        s.busy = true;
        assert_eq!(s.sample(282, 4800), Mode::Active);
        s.busy = false;
        assert_eq!(s.sample(342, 4800), Mode::Idle);
        assert!(s.controller.view.memory().is_none());
        s.request.last_use = s.start + Duration::from_secs(350);
        assert_eq!(s.event(350, None), Mode::Checking);
        assert_eq!(s.sample(351, 2050), Mode::Vram);
    }

    #[test]
    fn disabling_guard_and_turning_off_voice_are_independent() {
        let mut s = Simulation::new();
        assert_eq!(s.sample(0, 200), Mode::Vram);
        s.request.policy.guard = false;
        assert_eq!(s.event(1, None), Mode::Active);
        s.request.policy.guard = true;
        assert_eq!(s.event(2, None), Mode::Active);
        assert_eq!(s.sample(3, 300), Mode::Vram);
        s.request.policy.enabled = false;
        assert_eq!(s.event(4, None), Mode::Off);
        assert_eq!(s.sample(90, 16000), Mode::Off);
        assert!(s.controller.view.memory().is_none());
        s.request.policy.enabled = true;
        assert_eq!(s.event(91, None), Mode::Checking);
        assert_eq!(s.sample(92, 9500), Mode::Active);
        s.request.closing = true;
        assert_eq!(s.event(93, None), Mode::Off);
    }

    #[test]
    fn fullscreen_without_vram_guard_still_recovers_and_reentry_resets_the_timer() {
        let mut s = Simulation::new();
        s.request.policy.guard = false;
        s.request.policy.fullscreen = true;
        assert_eq!(s.event(0, None), Mode::Active);
        s.full = true;
        assert_eq!(s.event(1, None), Mode::Fullscreen);
        s.full = false;
        assert_eq!(s.event(3, None), Mode::Fullscreen);
        assert!(s
            .controller
            .view
            .pause()
            .unwrap()
            .1
            .contains("秒后开始加载"));
        s.full = true;
        assert_eq!(s.event(15, None), Mode::Fullscreen);
        assert!(s.controller.view.safe_since.is_none());
        s.full = false;
        assert_eq!(s.event(16, None), Mode::Fullscreen);
        assert_eq!(s.event(35, None), Mode::Fullscreen);
        assert_eq!(s.event(36, None), Mode::Active);
        assert!(s.controller.view.pause().is_none());
    }

    #[tokio::test]
    async fn active_samples_do_not_trigger_repeated_warmup_or_replay_after_disabling() {
        let mut s = Simulation::new();
        let state = GptSoVitsState::default();
        let output = VoiceOutputState::default();
        state.manager.demand.send_replace(s.request);
        s.sample(0, 8500);
        assert!(apply(&state, &output, s.controller.view).await);
        for t in (2..12).step_by(2) {
            s.sample(t, 6800 - t as u32);
            assert!(!apply(&state, &output, s.controller.view).await);
        }
        s.request.policy.enabled = false;
        state.manager.demand.send_replace(s.request);
        s.event(12, None);
        assert!(!apply(&state, &output, s.controller.view).await);
        assert!(!state.manager.request());
        assert!(gpt_sovits::ensure(&state).await.is_err());
        s.sample(600, 14000);
        assert!(!apply(&state, &output, s.controller.view).await);
    }

    #[tokio::test]
    async fn pause_cancels_preheat_and_rejects_queued_speech_even_if_recovery_is_fast() {
        let m = VoiceManager::default();
        let mut s = Simulation::new();
        m.demand.send_replace(s.request);
        s.sample(0, 9000);
        m.view.send_replace(s.controller.view);
        let work = m.while_active(async {
            s.sample(2, 100);
            m.view.send_replace(s.controller.view);
            assert!(!m.request());
            assert!(m
                .while_active::<()>(async { panic!("暂停时不能合成") })
                .await
                .is_err());
            for t in (4..=24).step_by(2) {
                s.sample(t, 8000);
                m.view.send_replace(s.controller.view);
            }
            std::future::pending::<Result<(), String>>().await
        });
        assert!(tokio::time::timeout(Duration::from_secs(1), work)
            .await
            .unwrap()
            .is_err());
        assert!(m.request());
        assert!(m.while_active(async { Ok(()) }).await.is_ok());
        m.close().await;
        assert!(!m.request());
    }

    /// 用真实采样和两个完整的离线冷启动验收。只注入一次低余量，不挤占其他程序的显存。
    #[tokio::test]
    #[ignore = "需要开发目录语音包及足够的 NVIDIA 显存，使用临时端口和配置副本"]
    async fn local_voice_release_and_recovery() {
        let directory = tempfile::tempdir().unwrap();
        let runtime = GptSoVitsState::isolated(directory.path());
        let output = VoiceOutputState::default();
        let mut controller = Controller::default();
        let request = Simulation::new().request;
        runtime.manager.demand.send_replace(request);
        let mut probe = Probe::default();
        let mut memory = probe.next().await.unwrap();
        assert!(memory.free_mib >= memory.resume_mib);
        let sample = |controller: &mut Controller, memory| {
            controller.update(
                request,
                Some(Reading::Valid(memory)),
                false,
                false,
                Instant::now(),
            )
        };
        assert!(apply(&runtime, &output, sample(&mut controller, memory)).await);
        println!("初始可用 {} MiB", memory.free_mib);
        for round in 1..=2 {
            let start = Instant::now();
            let synthesize = async {
                gpt_sovits::ensure(&runtime).await.unwrap();
                let status = gpt_sovits::status(&runtime).await;
                assert_eq!(status.status, "available");
                assert!(!status.external);
                println!("第 {round} 次加载耗时 {:?}", start.elapsed());
                let response = crate::voice_output::request_stream(
                    &runtime,
                    "今日はここまでにしましょうか。",
                    "calm",
                )
                .await
                .unwrap();
                let bytes = response.bytes().await.unwrap();
                assert!(bytes.starts_with(b"RIFF") && bytes.len() > 32_000);
                println!(
                    "第 {round} 次收到 {} 字节 WAV，含加载耗时 {:?}",
                    bytes.len(),
                    start.elapsed()
                );
            };
            tokio::pin!(synthesize);
            loop {
                tokio::select! {
                    _ = &mut synthesize => break,
                    next = probe.next() => {
                        memory = next.unwrap();
                        let view = sample(&mut controller, memory);
                        assert!(!apply(&runtime, &output, view).await);
                        assert_eq!(view.mode, Mode::Active, "真实显存不足，停止验收");
                    }
                }
            }
            memory = probe.next().await.unwrap();
            println!("合成后可用 {} MiB", memory.free_mib);
            if round == 2 {
                break;
            }
            let pressure = sample(
                &mut controller,
                Memory {
                    free_mib: 128,
                    ..memory
                },
            );
            let release = Instant::now();
            assert!(!apply(&runtime, &output, pressure).await);
            assert_eq!(gpt_sovits::status(&runtime).await.status, "paused_vram");
            assert!(!runtime.manager.request());
            assert!(gpt_sovits::local_client()
                .unwrap()
                .get(runtime.tts_url())
                .send()
                .await
                .is_err());
            println!("端口已关闭，回收耗时 {:?}", release.elapsed());
            tokio::time::timeout(Duration::from_secs(75), async {
                loop {
                    memory = probe.next().await.unwrap();
                    if apply(&runtime, &output, sample(&mut controller, memory)).await {
                        break;
                    }
                }
            })
            .await
            .unwrap();
            assert!(release.elapsed() >= RECOVERY);
            println!(
                "恢复时可用 {} MiB，等待 {:?}",
                memory.free_mib,
                release.elapsed()
            );
        }
        gpt_sovits::shutdown(&runtime).await;
        assert!(gpt_sovits::local_client()
            .unwrap()
            .get(runtime.tts_url())
            .send()
            .await
            .is_err());
    }
}
