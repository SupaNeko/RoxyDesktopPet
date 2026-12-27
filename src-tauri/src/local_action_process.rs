//! 用户手动启动的短期进程。每个动作由独立工作线程拥有，最多两个，不占用 WebView 线程。
//! 只使用直接子进程的句柄，不枚举、不按名称终止，也不接管脚本启动的其他程序。
use crate::local_action_protocol::Output;
use crate::local_action_store::{executable, Action};
use std::{
    env,
    io::{self, Read},
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_PIPE_NOT_CONNECTED},
    System::Pipes::PeekNamedPipe,
};

const CREATE_NO_WINDOW: u32 = 0x08000000;
const POLL_INTERVAL: Duration = Duration::from_millis(12);

#[derive(Debug, PartialEq, Eq)]
pub(super) enum End {
    Exited(i32, Option<String>),
    Failed(String),
    Cancelled,
    TimedOut,
}

fn system_environment(cmd: &mut Command) {
    // 不能继承 .env、模型和服务凭据、代理、解释器选项、虚拟环境激活变量或用户 PATH。
    cmd.env_clear();
    for name in [
        "SystemRoot",
        "SystemDrive",
        "WINDIR",
        "ComSpec",
        "TEMP",
        "TMP",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "ProgramData",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "OS",
        "PROCESSOR_ARCHITECTURE",
        "NUMBER_OF_PROCESSORS",
    ] {
        if let Some(value) = env::var_os(name) {
            cmd.env(name, value);
        }
    }
    if let Some(root) = env::var_os("SystemRoot") {
        let root = Path::new(&root);
        let system = root.join("System32");
        if let Ok(path) = env::join_paths([
            system.clone(),
            root.to_owned(),
            system.join(r"WindowsPowerShell\v1.0"),
        ]) {
            cmd.env("PATH", path);
        }
    }
}

pub(super) struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

impl Process {
    pub fn launch(action: &Action) -> Result<Self, String> {
        action.validate()?;
        let program = Path::new(&action.program);
        if !program.is_file() {
            return Err("「程序」不存在或不可访问，请重新选择解释器或可执行文件".into());
        }
        // 禁止标准库为批处理脚本隐式启动命令解释器，也检查文件链接解析后的扩展名。
        if !program.canonicalize().is_ok_and(|path| executable(&path)) {
            return Err("「程序」必须指向可访问的 .exe 文件".into());
        }
        let directory = action.directory()?;
        if !directory.is_dir() {
            return Err("「工作目录」不存在或不可访问，请重新选择或留空".into());
        }
        let mut cmd = Command::new(program);
        system_environment(&mut cmd);
        cmd.args(&action.args)
            .current_dir(directory)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd.spawn().map(Self).map_err(|err| {
            match err.raw_os_error() {
                Some(5 | 740) => "系统拒绝启动，请检查「程序」执行权限和是否要求管理员权限",
                Some(193 | 216) => "「程序」不是可在本机运行的 Windows 可执行文件",
                Some(2 | 3) => "找不到「程序」或「工作目录」，请检查路径",
                Some(267) => "「工作目录」无效，请重新选择或留空",
                Some(206) => "「程序」路径或参数过长，请缩短后重试",
                _ => "启动失败，请核对「程序」、参数和「工作目录」，并在终端用相同配置复现",
            }
            .into()
        })
    }

    pub fn monitor(
        mut self,
        timeout: Duration,
        stop: Receiver<()>,
        mut progress: impl FnMut(String),
    ) -> End {
        let deadline = Instant::now() + timeout;
        let (Some(mut stdout), Some(mut stderr)) = (self.0.stdout.take(), self.0.stderr.take())
        else {
            return End::Failed("无法建立插件输出管道".into());
        };
        let mut output = Output::default();
        let mut buffer = [0_u8; 8192];
        loop {
            if !matches!(stop.try_recv(), Err(TryRecvError::Empty)) {
                return End::Cancelled;
            }
            if Instant::now() >= deadline {
                return End::TimedOut;
            }
            let status = match self.0.try_wait() {
                Ok(status) => status,
                Err(_) => return End::Failed("无法读取动作进程状态".into()),
            };
            // 公平轮询两路管道。进程退出后只读取各自此刻剩余的字节，绝不等辅助进程关闭句柄。
            let out = drain(&mut stdout, &mut buffer, |bytes| output.push(bytes));
            let err = drain(&mut stderr, &mut buffer, |_| {});
            let (Ok(out), Ok(err)) = (out, err) else {
                return End::Failed("读取动作输出失败，请在终端复现".into());
            };
            if let Some(status) = status {
                return match status.code() {
                    Some(0) => End::Exited(0, output.finish()),
                    Some(code) => End::Exited(code, None),
                    None => End::Failed("动作进程异常结束".into()),
                };
            }
            if let Some(message) = output.progress(Instant::now()) {
                progress(message);
            }
            if out == 0 && err == 0 {
                let wait = deadline
                    .saturating_duration_since(Instant::now())
                    .min(POLL_INTERVAL);
                if !matches!(stop.recv_timeout(wait), Err(RecvTimeoutError::Timeout)) {
                    return End::Cancelled;
                }
            }
        }
    }
}

/// Windows 的同步匿名管道如果直接阻塞读，脚本留下的辅助进程可能使读取线程永远等不到 EOF。
/// 当前工作线程是两个读取端的唯一所有者。每轮只读检查时已就绪的数据，不向其他线程转交句柄。
fn drain(
    pipe: &mut (impl AsRawHandle + Read),
    buffer: &mut [u8],
    mut consume: impl FnMut(&[u8]),
) -> io::Result<usize> {
    let mut ready = 0;
    // SAFETY: 管道由调用方独占且在调用期间存活。只查询可读长度，不向空指针写入。
    let ok = unsafe {
        PeekNamedPipe(
            pipe.as_raw_handle(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            &mut ready,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        let error = io::Error::last_os_error();
        return match error.raw_os_error().map(|code| code as u32) {
            Some(ERROR_BROKEN_PIPE | ERROR_PIPE_NOT_CONNECTED | ERROR_NO_DATA) => Ok(0),
            _ => Err(error),
        };
    }
    let mut remaining = ready as usize;
    while remaining > 0 {
        let count = remaining.min(buffer.len());
        let n = pipe.read(&mut buffer[..count])?;
        if n == 0 {
            break;
        }
        consume(&buffer[..n]);
        remaining -= n;
    }
    Ok(ready as usize - remaining)
}
