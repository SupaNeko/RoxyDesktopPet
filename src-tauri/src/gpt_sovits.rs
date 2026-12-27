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

const HEALTH_URL: &str = "http://127.0.0.1:9880/docs";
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
    inner: Mutex<Runtime>,
    start: Mutex<()>,
    gpu: tokio::sync::OnceCell<String>,
    closing: AtomicBool,
}

struct Runtime {
    child: Option<Child>,
    status: String,
    detail: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct VoiceRuntimeStatus {
    pub status: String,
    pub detail: String,
    pub gpu: Option<String>,
}

impl Default for GptSoVitsState {
    fn default() -> Self {
        Self {
            start: Mutex::default(),
            gpu: tokio::sync::OnceCell::new(),
            closing: AtomicBool::new(false),
            inner: Mutex::new(Runtime {
                child: None,
                status: "not_configured".into(),
                detail: "请将洛琪希语音扩展包解压到程序目录下的 voice 文件夹".into(),
            }),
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
    let mut command = Command::new("nvidia-smi");
    command.kill_on_drop(true);
    command.args([
        "--query-gpu=name,driver_version,memory.total",
        "--format=csv,noheader,nounits",
    ]);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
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
        Ok(line)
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

async fn health_available() -> bool {
    let Ok(client) = local_client() else {
        return false;
    };
    client
        .get(HEALTH_URL)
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
    let gpu = match gpu_name(state).await {
        Ok(gpu) => gpu,
        Err(detail) => {
            return VoiceRuntimeStatus {
                status: "unsupported_gpu".into(),
                detail,
                gpu: None,
            }
        }
    };
    if let Err(detail) = load_bundle() {
        return VoiceRuntimeStatus {
            status: "not_configured".into(),
            detail,
            gpu: Some(gpu),
        };
    }
    if health_available().await {
        return VoiceRuntimeStatus {
            status: "available".into(),
            detail: "GPT-SoVITS 本地推理服务已就绪".into(),
            gpu: Some(gpu),
        };
    }
    let inner = state.inner.lock().await;
    VoiceRuntimeStatus {
        status: inner.status.clone(),
        detail: inner.detail.clone(),
        gpu: Some(gpu),
    }
}

/// 确认服务可用，同时返回这次加载选中的参考目录，避免为同一句话重复读取清单。
pub async fn ensure(state: &GptSoVitsState) -> Result<PathBuf, String> {
    let _guard = state.start.lock().await;
    if state.closing.load(Ordering::Acquire) {
        return Err("应用正在退出".into());
    }
    match ensure_inner(state).await {
        Ok(references) => Ok(references),
        Err(error) => {
            log_error!("语音扩展启动失败：{error}");
            let mut inner = state.inner.lock().await;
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
    if health_available().await {
        let mut inner = state.inner.lock().await;
        inner.status = "available".into();
        inner.detail = format!("GPT-SoVITS 已就绪，GPU：{gpu}");
        return Ok(references);
    }
    let root = extension_root();

    // 旧播放取消时，已启动的加载进程仍可能在预热。复用进程且继续等到健康检查通过。
    let running = {
        let mut inner = state.inner.lock().await;
        match inner.child.as_mut() {
            Some(child) => child.try_wait().map_err(|e| e.to_string())?.is_none(),
            None => false,
        }
    };
    if !running {
        let cuda = python_cuda_check(&python, &root).await?;
        let mut inner = state.inner.lock().await;
        if state.closing.load(Ordering::Acquire) {
            return Err("应用正在退出".into());
        }
        let mut command = Command::new(&python);
        // api_v2.py 及其内部模块（TTS.py / sv.py 等）大量依赖 os.getcwd() 定位
        // GPT_SoVITS 包和模型路径，官方约定 cwd 必须是 GPT-SoVITS 仓库根目录。
        let sovits_dir = api.parent().ok_or("语音扩展 API 路径无效")?.to_path_buf();
        command
            .current_dir(&sovits_dir)
            .arg(&api)
            .args(["-a", "127.0.0.1", "-p", "9880", "-c"])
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
        inner.status = "starting".into();
        inner.detail = format!("正在加载 v2ProPlus 模型，{cuda}");
        log_info!("语音推理进程已启动，CUDA 版本为 {cuda}");
    }

    let deadline = tokio::time::Instant::now() + Duration::from_secs(120);
    while tokio::time::Instant::now() < deadline {
        if state.closing.load(Ordering::Acquire) {
            return Err("应用正在退出".into());
        }
        if health_available().await {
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
    state.closing.store(true, Ordering::Release);
    let child = {
        let mut inner = state.inner.lock().await;
        inner.status = "not_started".into();
        inner.child.take()
    };
    if let Some(mut child) = child {
        let _ = child.start_kill();
        let _ = tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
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
}
