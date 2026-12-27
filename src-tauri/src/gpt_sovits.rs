use serde::Deserialize;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    OnceLock,
};
use std::time::Duration;
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

const EXPECTED_MODEL_VERSION: &str = "v2ProPlus";

#[derive(Debug, Deserialize)]
struct VoiceBundleManifest {
    bundle_version: String,
    model_version: String,
    python: String,
    api_entry: String,
    config: String,
    references: String,
}

pub struct GptSoVitsState {
    pub manager: crate::voice_manager::VoiceManager,
    port: u16,
    #[cfg(test)]
    test_config: Option<PathBuf>,
    inner: Mutex<Runtime>,
    start: Mutex<()>,
    gpu: tokio::sync::OnceCell<String>,
    closing: AtomicBool,
}

struct Runtime {
    child: Option<Child>,
    checked_python: Option<PathBuf>,
    status: String,
    detail: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct VoiceRuntimeStatus {
    pub status: String,
    pub detail: String,
    pub gpu: Option<String>,
    pub memory: Option<crate::voice_vram::Memory>,
    pub monitor_unavailable: bool,
    pub external: bool,
}

impl Default for GptSoVitsState {
    fn default() -> Self {
        Self {
            manager: Default::default(),
            port: 9880,
            #[cfg(test)]
            test_config: None,
            start: Mutex::default(),
            gpu: tokio::sync::OnceCell::new(),
            closing: AtomicBool::new(false),
            inner: Mutex::new(Runtime {
                child: None,
                checked_python: None,
                status: "not_configured".into(),
                detail: "请将洛琪希语音扩展包解压到程序目录下的 voice 文件夹".into(),
            }),
        }
    }
}

impl GptSoVitsState {
    pub fn tts_url(&self) -> String {
        format!("http://127.0.0.1:{}/tts", self.port)
    }

    #[cfg(test)]
    pub fn isolated(directory: &Path) -> Self {
        let port = std::net::TcpListener::bind(("127.0.0.1", 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let config = directory.join("tts_infer.yaml");
        std::fs::copy(load_bundle().unwrap().config, &config).unwrap();
        Self {
            port,
            test_config: Some(config),
            ..Self::default()
        }
    }
}

pub fn extension_root() -> PathBuf {
    crate::config::app_dir().join("voice")
}

pub(crate) fn resolve_relative(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let path = Path::new(relative);
    if relative.trim().is_empty()
        || path.is_absolute()
        || path.components().any(|part| {
            matches!(
                part,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(format!("语音扩展清单包含不安全路径：{relative}"));
    }
    Ok(root.join(path))
}

struct VoiceBundle {
    python: PathBuf,
    api: PathBuf,
    config: PathBuf,
    references: PathBuf,
}

fn load_bundle() -> Result<VoiceBundle, String> {
    let root = extension_root();
    let path = root.join("manifest.json");
    let content = std::fs::read_to_string(&path)
        .map_err(|_| format!("未找到语音扩展：{}", path.display()))?;
    let manifest: VoiceBundleManifest =
        serde_json::from_str(&content).map_err(|error| format!("语音扩展清单无效：{error}"))?;
    if manifest.model_version != EXPECTED_MODEL_VERSION {
        return Err(format!(
            "语音扩展模型版本不匹配：需要 {EXPECTED_MODEL_VERSION}，实际为 {}",
            manifest.model_version
        ));
    }
    if manifest.bundle_version.trim().is_empty() {
        return Err("语音扩展清单缺少 bundle_version".into());
    }
    let app = if cfg!(debug_assertions) {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    } else {
        crate::config::app_dir()
    };
    resolve_bundle(&root, &app, manifest)
}

pub fn check_bundle() -> Result<(), String> {
    load_bundle().map(|_| ())
}

fn resolve_bundle(
    root: &Path,
    app: &Path,
    manifest: VoiceBundleManifest,
) -> Result<VoiceBundle, String> {
    let required = |name: &str, relative: &str| {
        let path = resolve_relative(root, relative)?;
        if !path.is_file() {
            return Err(format!("语音扩展缺少{name}：{}", path.display()));
        }
        Ok(path)
    };
    // 参考随桌宠更新。重新解压旧扩展不会覆盖新版参考，便携版仍能使用扩展自带的清单。
    let bundled = app.join("resources/voice/roxy/references");
    let extension = resolve_relative(root, &manifest.references)?;
    let references = [bundled, extension]
        .into_iter()
        .find(|dir| dir.join("manifest.json").is_file())
        .ok_or("语音扩展缺少洛琪希参考音频清单")?;
    Ok(VoiceBundle {
        python: required("Python", &manifest.python)?,
        api: required("API", &manifest.api_entry)?,
        config: required("配置", &manifest.config)?,
        references,
    })
}

async fn nvidia_gpu() -> Result<String, String> {
    let mut command = crate::voice_vram::nvidia_command();
    command.arg("--query-gpu=name,driver_version");
    let output = tokio::time::timeout(Duration::from_secs(5), command.output())
        .await
        .map_err(|_| "NVIDIA 驱动检测超时")?
        .map_err(|_| "未检测到 NVIDIA 驱动或 nvidia-smi".to_string())?;
    if !output.status.success() {
        return Err("NVIDIA 驱动检测失败".into());
    }
    let line = String::from_utf8_lossy(&output.stdout)
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_string();
    if line.is_empty() {
        Err("未检测到可用的 NVIDIA GPU".into())
    } else {
        Ok(match line.rsplit_once(',') {
            Some((name, version)) => format!("{} · 驱动 {}", name.trim(), version.trim()),
            None => line,
        })
    }
}

/// 本机回环健康检查和合成共用连接，绕过系统代理，也不跟随外部重定向。
pub fn local_client() -> Result<&'static reqwest::Client, String> {
    static LOCAL: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
    LOCAL
        .get_or_init(|| {
            reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(2))
                .timeout(Duration::from_secs(90))
                .build()
                .map_err(|_| "初始化本地语音客户端失败".into())
        })
        .as_ref()
        .map_err(Clone::clone)
}

async fn health_available(state: &GptSoVitsState) -> bool {
    let Ok(client) = local_client() else {
        return false;
    };
    client
        .get(format!("http://127.0.0.1:{}/docs", state.port))
        .timeout(Duration::from_millis(800))
        .send()
        .await
        .is_ok_and(|r| r.status().is_success())
}

async fn gpu_name(state: &GptSoVitsState) -> Result<String, String> {
    state.gpu.get_or_try_init(nvidia_gpu).await.cloned()
}

async fn python_cuda_check(python: &Path, root: &Path) -> Result<String, String> {
    let mut command = Command::new(python);
    command.kill_on_drop(true)
        .current_dir(root)
        .args([
            "-c",
            "import torch; assert torch.cuda.is_available(), 'torch.cuda.is_available() is false'; print(f'{torch.__version__}|{torch.version.cuda}|{torch.cuda.get_device_name(0)}')",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    let output = tokio::time::timeout(std::time::Duration::from_secs(30), command.output())
        .await
        .map_err(|_| "PyTorch CUDA 自检超时".to_string())?
        .map_err(|error| format!("无法执行语音扩展 Python：{error}"))?;
    if !output.status.success() {
        return Err("PyTorch CUDA 自检失败，请检查扩展包和显卡驱动".into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

pub async fn status(state: &GptSoVitsState) -> VoiceRuntimeStatus {
    let gpu = gpu_name(state).await;
    let bundle = load_bundle();
    let available = gpu.is_ok() && bundle.is_ok() && health_available(state).await;
    let snapshot = state.manager.snapshot();
    let mut inner = state.inner.lock().await;
    let owned = inner
        .child
        .as_mut()
        .is_some_and(|child| matches!(child.try_wait(), Ok(None)));
    let (status, detail) = if let Err(error) = &gpu {
        ("unsupported_gpu", error.clone())
    } else if let Err(error) = bundle {
        ("not_configured", error)
    } else if let Some(paused) = snapshot.pause() {
        paused
    } else if available {
        ("available", "GPT-SoVITS 本地推理服务已就绪".into())
    } else if inner.status == "available" || inner.status == "not_configured" {
        ("not_started", "本地语音服务尚未启动".into())
    } else {
        (inner.status.as_str(), inner.detail.clone())
    };
    VoiceRuntimeStatus {
        status: status.into(),
        detail,
        gpu: gpu.ok(),
        memory: snapshot.memory(),
        monitor_unavailable: snapshot.unavailable(),
        external: available && !owned,
    }
}

/// 确认服务可用，同时返回这次加载选中的参考目录，避免为同一句话重复读取清单。
pub async fn ensure(state: &GptSoVitsState) -> Result<PathBuf, String> {
    if state.closing.load(Ordering::Acquire) {
        return Err("应用正在退出".into());
    }
    state.manager.while_active(ensure_serialized(state)).await
}

async fn ensure_serialized(state: &GptSoVitsState) -> Result<PathBuf, String> {
    let _guard = state.start.lock().await;
    if state.closing.load(Ordering::Acquire) {
        return Err("应用正在退出".into());
    }
    match ensure_inner(state).await {
        Ok(references) => Ok(references),
        Err(error) => {
            log_error!("语音扩展启动失败：{error}");
            let mut inner = state.inner.lock().await;
            inner.checked_python = None;
            inner.status = if error.contains("未检测到 NVIDIA") || error.contains("NVIDIA 驱动")
            {
                "unsupported_gpu".into()
            } else if error.contains("未找到语音扩展") || error.contains("语音扩展缺少")
            {
                "not_configured".into()
            } else {
                "error".into()
            };
            inner.detail = error.clone();
            Err(error)
        }
    }
}

async fn ensure_inner(state: &GptSoVitsState) -> Result<PathBuf, String> {
    let gpu = gpu_name(state).await?;
    let VoiceBundle {
        python,
        api,
        config,
        references,
    } = load_bundle()?;
    if health_available(state).await {
        let mut inner = state.inner.lock().await;
        inner.status = "available".into();
        inner.detail = format!("GPT-SoVITS 已就绪，GPU：{gpu}");
        return Ok(references);
    }
    let root = extension_root();

    // 旧播放取消时，已启动的加载进程仍可能在预热。复用进程且继续等到健康检查通过。
    let (running, checked) = {
        let mut inner = state.inner.lock().await;
        let running = match inner.child.as_mut() {
            Some(child) => child.try_wait().map_err(|e| e.to_string())?.is_none(),
            None => false,
        };
        (running, inner.checked_python.as_ref() == Some(&python))
    };
    if !running {
        // 同一次桌宠运行、同一个解释器只做一次成功的 CUDA 自检。任何启动失败都会失效。
        // 仅缓存路径，不保留导入 torch 的进程、CUDA 上下文或模型权重。
        if !checked {
            let mut inner = state.inner.lock().await;
            inner.status = "starting".into();
            inner.detail = "正在检查语音扩展的 CUDA 环境".into();
            drop(inner);
            let cuda = python_cuda_check(&python, &root).await?;
            log_info!("语音扩展 CUDA 自检通过，版本为 {cuda}");
        }
        let mut inner = state.inner.lock().await;
        if state.closing.load(Ordering::Acquire) {
            return Err("应用正在退出".into());
        }
        let mut command = Command::new(&python);
        #[cfg(test)]
        let config = state.test_config.clone().unwrap_or(config);
        #[cfg(test)]
        command
            .env("HF_HUB_OFFLINE", "1")
            .env("TRANSFORMERS_OFFLINE", "1")
            .env("PYTHONDONTWRITEBYTECODE", "1");
        // api_v2.py 及其内部模块（TTS.py / sv.py 等）大量依赖 os.getcwd() 定位
        // GPT_SoVITS 包和模型路径，官方约定 cwd 必须是 GPT-SoVITS 仓库根目录。
        let sovits_dir = api.parent().ok_or("语音扩展 API 路径无效")?.to_path_buf();
        command
            .current_dir(&sovits_dir)
            .arg(&api)
            .args(["-a", "127.0.0.1", "-p", &state.port.to_string(), "-c"])
            .arg(&config)
            .stdin(Stdio::null())
            // 扩展进程可能直接打印待合成文本，不把原始输出追加到应用日志。
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .env("PYTHONIOENCODING", "utf-8");
        #[cfg(windows)]
        command.creation_flags(0x08000000);
        inner.child = Some(
            command
                .spawn()
                .map_err(|error| format!("启动 GPT-SoVITS 失败：{error}"))?,
        );
        inner.checked_python = Some(python);
        inner.status = "starting".into();
        inner.detail = "正在加载 v2ProPlus 模型，首次启动可能需要几十秒".into();
        log_info!("语音推理进程已启动，复用本次运行的 CUDA 自检={checked}");
    }

    let deadline = tokio::time::Instant::now() + Duration::from_secs(120);
    while tokio::time::Instant::now() < deadline {
        if state.closing.load(Ordering::Acquire) {
            return Err("应用正在退出".into());
        }
        if health_available(state).await {
            let mut inner = state.inner.lock().await;
            inner.status = "available".into();
            inner.detail = format!("GPT-SoVITS 已就绪，GPU：{gpu}");
            log_info!("本地语音服务已就绪，显卡为 {gpu}");
            return Ok(references);
        }
        {
            let mut inner = state.inner.lock().await;
            if let Some(child) = inner.child.as_mut() {
                if let Some(exit) = child.try_wait().map_err(|error| error.to_string())? {
                    inner.child = None;
                    inner.status = "error".into();
                    inner.detail = format!("GPT-SoVITS 启动失败（{exit}），请检查扩展包和显卡驱动");
                    log_error!("语音推理进程在加载时退出：{exit}");
                    return Err(inner.detail.clone());
                }
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }

    let mut inner = state.inner.lock().await;
    if let Some(child) = inner.child.as_mut() {
        let _ = child.start_kill();
    }
    inner.child = None;
    inner.status = "error".into();
    inner.detail = "GPT-SoVITS 启动超时，请检查扩展包和显卡驱动".into();
    Err(inner.detail.clone())
}

/// 仅回收本进程创建的子进程。复用的本地服务或相同 Python 路径下的其他任务不归本应用管理。
pub async fn shutdown(state: &GptSoVitsState) {
    if state.closing.swap(true, Ordering::AcqRel) {
        return;
    }
    state.manager.close().await;
    release(state).await;
}

/// 暂停先撤销启动许可，再和启动任务串行回收。只有退出应用会永久关闭许可。
pub async fn release(state: &GptSoVitsState) {
    let _guard = state.start.lock().await;
    let child = {
        let mut inner = state.inner.lock().await;
        inner.status = "not_started".into();
        inner.detail = "本地语音服务已停止".into();
        inner.child.take()
    };
    if let Some(mut child) = child {
        let _ = child.start_kill();
        match tokio::time::timeout(Duration::from_secs(3), child.wait()).await {
            Ok(Ok(_)) => log_info!("已回收桌宠启动的语音进程"),
            _ => log_warn!("未能确认语音进程已退出"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn manifest_paths_must_stay_relative() {
        let base = Path::new("voice");
        assert!(resolve_relative(base, "").is_err());
        assert!(resolve_relative(base, "../other").is_err());
        assert!(resolve_relative(base, "/outside").is_err());
        assert_eq!(
            resolve_relative(base, "runtime/python.exe").unwrap(),
            base.join("runtime/python.exe")
        );
    }

    #[test]
    fn app_references_take_precedence_over_an_older_voice_extension() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        let root = app.join("voice");
        let extension = root.join("references");
        let bundled = app.join("resources/voice/roxy/references");
        let manifest = || VoiceBundleManifest {
            bundle_version: "1.0.1".into(),
            model_version: EXPECTED_MODEL_VERSION.into(),
            python: "python.exe".into(),
            api_entry: "api_v2.py".into(),
            config: "config.yaml".into(),
            references: "references".into(),
        };
        std::fs::create_dir_all(&extension).unwrap();
        for file in ["python.exe", "api_v2.py", "config.yaml"] {
            std::fs::write(root.join(file), "").unwrap();
        }
        assert!(resolve_bundle(&root, app, manifest()).is_err());
        std::fs::write(extension.join("manifest.json"), "{}").unwrap();
        assert_eq!(
            resolve_bundle(&root, app, manifest()).unwrap().references,
            extension
        );
        std::fs::create_dir_all(&bundled).unwrap();
        std::fs::write(bundled.join("manifest.json"), "{}").unwrap();
        assert_eq!(
            resolve_bundle(&root, app, manifest()).unwrap().references,
            bundled
        );
        let mut invalid = manifest();
        invalid.references = "../other".into();
        assert!(resolve_bundle(&root, app, invalid).is_err());
    }

    #[tokio::test]
    async fn shutdown_prevents_starting_new_processes() {
        let state = GptSoVitsState::default();
        shutdown(&state).await;
        assert_eq!(ensure(&state).await.unwrap_err(), "应用正在退出");
    }

    #[tokio::test]
    async fn temporary_release_reaps_only_the_owned_process() {
        use tokio::io::AsyncReadExt;
        // 让测试程序的副本临时充当两个相同路径的服务。测试失败时也会随句柄销毁。
        if std::env::var_os("ROXY_TEST_VOICE_CHILD").is_some() {
            std::thread::sleep(Duration::from_secs(20));
            return;
        }
        let launch = || {
            let mut command = Command::new(std::env::current_exe().unwrap());
            #[cfg(windows)]
            command.creation_flags(0x08000000);
            command
                .args([
                    "--exact",
                    "gpt_sovits::tests::temporary_release_reaps_only_the_owned_process",
                ])
                .env("ROXY_TEST_VOICE_CHILD", "1")
                .stdout(Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .unwrap()
        };
        let state = GptSoVitsState::default();
        let mut other = launch();
        for _ in 0..2 {
            let mut child = launch();
            let mut pipe = child.stdout.take().unwrap();
            state.inner.lock().await.child = Some(child);
            release(&state).await;
            tokio::time::timeout(Duration::from_secs(3), pipe.read_to_end(&mut Vec::new()))
                .await
                .unwrap()
                .unwrap();
            assert!(state.inner.lock().await.child.is_none());
            assert!(!state.closing.load(Ordering::Acquire));
            assert!(other.try_wait().unwrap().is_none());
        }
        shutdown(&state).await;
        assert!(other.try_wait().unwrap().is_none());
        other.kill().await.unwrap();
    }
}
