//! 语音服务的本地显存探针。复用一个隐藏的驱动工具进程，只读整卡容量和余量。
//! 与提供给对话模型的系统感知无关，不查询进程、标题或正在运行的游戏。
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader, Lines};
use tokio::process::{Child, ChildStdout, Command};
use tokio::time::{sleep_until, timeout_at, Instant};

const READ_TIMEOUT: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Memory {
    pub total_mib: u32,
    pub free_mib: u32,
    pub pause_mib: u32,
    pub resume_mib: u32,
}

impl Memory {
    fn parse(line: &str) -> Option<Self> {
        let (total, free) = line.split_once(',')?;
        let total_mib = total.trim().parse::<u32>().ok()?;
        let free_mib = free.trim().parse::<u32>().ok()?;
        if total_mib == 0 || free_mib > total_mib {
            return None;
        }
        // 空出约 1/8 显存。恢复时还要容纳 v2ProPlus 实测约 2 GiB 的加载峰值和抖动。
        let pause_mib = total_mib.div_ceil(2048).clamp(2, 8) * 256;
        let headroom = total_mib.saturating_sub(pause_mib + 512).clamp(2304, 3072);
        Some(Self {
            total_mib,
            free_mib,
            pause_mib,
            resume_mib: pause_mib + headroom,
        })
    }
}

pub fn nvidia_command() -> Command {
    let mut command = Command::new("nvidia-smi");
    command
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    // 扩展默认使用 cuda:0。显式指定可见卡时，检测与展示使用同一张卡。
    let visible = std::env::var("CUDA_VISIBLE_DEVICES").unwrap_or_default();
    let id = visible.split(',').next().unwrap_or_default().trim();
    let id = if id.parse::<u32>().is_ok() || id.starts_with("GPU-") {
        id
    } else {
        "0"
    };
    command
        .arg(format!("--id={id}"))
        .arg("--format=csv,noheader,nounits");
    command
}

struct Stream {
    _child: Child,
    lines: Lines<BufReader<ChildStdout>>,
    deadline: Instant,
}

impl Stream {
    fn open() -> Option<Self> {
        let mut child = nvidia_command()
            .args(["--query-gpu=memory.total,memory.free", "--loop=2"])
            .stdout(Stdio::piped())
            .spawn()
            .ok()?;
        let lines = BufReader::new(child.stdout.take()?).lines();
        Some(Self {
            _child: child,
            lines,
            deadline: Instant::now() + READ_TIMEOUT,
        })
    }
}

#[derive(Default)]
pub struct Probe {
    stream: Option<Stream>,
    retry_at: Option<Instant>,
}

impl Probe {
    /// next_line 可安全地被设置变更或用户发言打断。重复唤醒不能延长超时。
    pub async fn next(&mut self) -> Option<Memory> {
        if let Some(at) = self.retry_at {
            sleep_until(at).await;
        }
        if self.stream.is_none() {
            self.stream = Stream::open();
        }
        if let Some(stream) = &mut self.stream {
            if let Ok(Ok(Some(line))) = timeout_at(stream.deadline, stream.lines.next_line()).await
            {
                if let Some(memory) = Memory::parse(&line) {
                    stream.deadline = Instant::now() + READ_TIMEOUT;
                    self.retry_at = None;
                    return Some(memory);
                }
            }
        }
        self.stream = None;
        self.retry_at = Some(Instant::now() + RETRY);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_samples_and_keeps_space_for_reloading() {
        for text in ["", "0, 0", "16376, N/A", "20,21", "-1,12", "8000, 1, 2"] {
            assert!(Memory::parse(text).is_none(), "{text}");
        }
        let card = Memory::parse("16376, 6050\r\n").unwrap();
        assert_eq!((card.pause_mib, card.resume_mib), (2048, 5120));
        let small = Memory::parse("4096, 0").unwrap();
        assert_eq!((small.pause_mib, small.resume_mib), (512, 3584));
    }

    #[tokio::test]
    #[ignore = "需要本机 NVIDIA 驱动，手动确认连续采样"]
    async fn local_driver_samples() {
        let mut probe = Probe::default();
        let first = probe.next().await.unwrap();
        let next = probe.next().await.unwrap();
        assert_eq!(first.total_mib, next.total_mib);
        println!("{first:?} -> {next:?}");
    }
}
