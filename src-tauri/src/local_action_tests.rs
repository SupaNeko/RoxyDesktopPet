//! 使用临时登记、无业务含义的短脚本和真实 Windows 管道验收。无需模型、网络或 MCP。
use crate::{
    local_action_store::{Change, Draft},
    local_actions::{LocalActions, Phase, Run, Status},
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::time::{sleep, timeout};

struct Fixture {
    root: tempfile::TempDir,
    state: LocalActions,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::Builder::new()
            .prefix("本地 动作 ")
            .tempdir()
            .unwrap();
        let state = LocalActions::new(root.path());
        Self { root, state }
    }

    fn update(&self, change: Change) {
        let revision = self.state.snapshot().unwrap().revision;
        self.state.change(revision, change).unwrap();
    }

    fn add(&self, program: PathBuf, args: Vec<String>, seconds: u32) -> String {
        let draft = Draft {
            icon: None,
            id: None,
            name: format!(
                "临时动作 {}",
                self.state.snapshot().unwrap().actions.len() + 1
            ),
            program: path(&program),
            args,
            cwd: Some(path(self.root.path())),
            timeout_sec: seconds,
        };
        self.update(Change::Save { draft });
        self.state
            .snapshot()
            .unwrap()
            .actions
            .last()
            .unwrap()
            .action
            .id
            .clone()
    }

    fn enable(&self, id: &str) {
        self.update(Change::Trust { id: id.into() });
        self.update(Change::Master { enabled: true });
    }

    fn powershell(&self, body: &str, seconds: u32) -> String {
        let program = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        let file = self
            .root
            .path()
            .join(format!("临时 脚本 {}.ps1", uuid::Uuid::new_v4()));
        fs::write(&file,format!("\u{feff}$ErrorActionPreference='Stop'\n[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)\n{body}\n")).unwrap();
        self.add(
            program,
            vec![
                "-NoLogo".into(),
                "-NoProfile".into(),
                "-NonInteractive".into(),
                "-File".into(),
                path(&file),
                "中文 空格".into(),
                "a&b|c".into(),
            ],
            seconds,
        )
    }

    fn latest(&self, id: &str) -> Option<Run> {
        self.state
            .snapshot()
            .unwrap()
            .actions
            .into_iter()
            .find(|item| item.action.id == id)
            .and_then(|item| item.last_run)
    }

    async fn run(&self, id: &str) -> Result<(), String> {
        self.state.start(id.into(), |_| {}).await
    }

    async fn wait(&self, id: &str) -> Run {
        timeout(Duration::from_secs(15), async {
            loop {
                if let Some(run) = self.latest(id).filter(|r| r.status != Status::Running) {
                    return run;
                }
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("等待动作超时")
    }

    async fn wait_for_file(&self, name: &str) {
        timeout(Duration::from_secs(8), async {
            while !self.root.path().join(name).is_file() {
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("临时进程未按期写入测试标记 {name}"));
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.state.shutdown();
    }
}

fn path(p: &Path) -> String {
    p.to_str().unwrap().into()
}

#[tokio::test]
async fn no_autorun_rechecks_permissions_and_never_removes_user_files() {
    let f = Fixture::new();
    assert!(f.state.quick().is_empty());
    let id = f.powershell("[IO.File]::WriteAllText('marker','ok')", 8);
    assert!(f.run(&id).await.unwrap_err().contains("总开关"));
    f.update(Change::Master { enabled: true });
    assert!(f.run(&id).await.unwrap_err().contains("信任"));
    assert!(f.run("伪造 ID").await.is_err());
    assert!(f.state.change(0, Change::Trust { id: id.clone() }).is_err());
    assert!(f.state.quick().is_empty());
    let next = f.powershell("exit 0", 8);
    f.enable(&id);
    f.enable(&next);
    f.update(Change::Pin {
        id: next.clone(),
        pinned: true,
    });
    assert_eq!(f.state.quick_count(), 2);
    let entries = f.state.quick();
    assert_eq!(entries[0].id, next);
    let projected = serde_json::to_value(&entries[0]).unwrap();
    assert_eq!(projected.as_object().unwrap().len(), 3);
    for key in ["id", "name", "running"] {
        assert!(projected.get(key).is_some());
    }
    let other = LocalActions::new(f.root.path());
    assert_eq!(other.quick().len(), 2);
    assert!(other.snapshot().unwrap().actions[0].last_run.is_none());
    assert!(!f.root.path().join("marker").exists());
    let script = f.state.snapshot().unwrap().actions[0].action.args[4].clone();
    f.update(Change::Remove { id: id.clone() });
    assert!(Path::new(&script).exists());
    assert!(f.run(&id).await.is_err());
    assert!(other.start(id, |_| {}).await.is_err());
    assert!(!f.root.path().join("marker").exists());
}

#[tokio::test]
async fn streams_are_drained_together_and_result_requires_zero_exit() {
    let f = Fixture::new();
    let id=f.powershell(r#"
if ($args.Count -ne 2 -or $args[0] -ne '中文 空格' -or $args[1] -ne 'a&b|c') { exit 8 }
if ($env:ROXY_TEST_NO_INHERIT -or $env:DEEPSEEK_API_KEY -or $env:NODE_OPTIONS -or $env:PYTHONPATH) { exit 9 }
if ([Console]::In.Read() -ne -1) { exit 10 }
[Console]::WriteLine('ROXY {"type":"progress","message":"已就绪"}')
[Console]::Out.Flush()
$noise='x'*65536
for ($i=0; $i -lt 80; $i++) {
  [Console]::Error.WriteLine($noise)
  [Console]::WriteLine($noise)
}
[Console]::WriteLine('ROXY {"type":"result","message":"前一个结果"}')
[Console]::Write('ROXY {"type":"result","message":"正确结果"}')
[Console]::Error.WriteLine('ROXY {"type":"result","message":"不要展示"}')
exit 0
"#,12);
    f.enable(&id);
    let events = Arc::new(Mutex::new(Vec::new()));
    let finished = Arc::new(tokio::sync::Notify::new());
    let signal = finished.clone();
    let collect = events.clone();
    f.state
        .start(id.clone(), move |phase| {
            collect.lock().unwrap().push(phase);
            if phase == Phase::Finished {
                signal.notify_one();
            }
        })
        .await
        .unwrap();
    let result = f.wait(&id).await;
    timeout(Duration::from_secs(2), finished.notified())
        .await
        .unwrap();
    assert_eq!(result.exit_code, Some(0), "{:?}", result);
    assert_eq!(result.status, Status::Success);
    assert_eq!(result.message, "正确结果");
    assert_eq!(
        *events.lock().unwrap(),
        vec![Phase::Started, Phase::Progress, Phase::Finished]
    );
    let notices = f.state.take_notices();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].phase, Phase::Finished);
    assert_eq!(notices[0].message, "正确结果");
    assert!(f.state.take_notices().is_empty());
    let registry = fs::read_to_string(f.root.path().join("local-actions.json")).unwrap();
    assert!(!registry.contains("正确结果") && !registry.contains(&result.run_id));
    let restarted = LocalActions::new(f.root.path());
    assert!(restarted.snapshot().unwrap().actions[0].last_run.is_none());
    let id = f.powershell(
        r#"Write-Output 'ROXY {"type":"result","message":"错误的成功提示"}'
exit 23"#,
        8,
    );
    f.enable(&id);
    f.run(&id).await.unwrap();
    let result = f.wait(&id).await;
    assert_eq!(result.status, Status::Failed);
    assert_eq!(result.exit_code, Some(23));
    assert!(result.message.contains("23") && !result.message.contains("成功提示"));
}

#[tokio::test]
async fn duplicate_global_limit_cancel_and_shutdown_do_not_race() {
    let f = Fixture::new();
    let id = f.powershell("Start-Sleep -Seconds 10", 15);
    let second = f.powershell("Start-Sleep -Seconds 10", 15);
    let third = f.powershell("Start-Sleep -Seconds 10", 15);
    for id in [&id, &second, &third] {
        f.enable(id);
    }
    let (a, b) = tokio::join!(f.run(&id), f.run(&id));
    assert_ne!(a.is_ok(), b.is_ok());
    assert!(a.and(b).unwrap_err().contains("正在运行"));
    let run = f.latest(&id).unwrap();
    assert!(f.state.quick()[0].running);
    f.run(&second).await.unwrap();
    assert!(f.run(&third).await.unwrap_err().contains("两个"));
    assert!(f.state.cancel(&id, "无效编号").is_err());
    assert!(f
        .state
        .change(
            f.state.snapshot().unwrap().revision,
            Change::Remove { id: id.clone() }
        )
        .is_err());
    f.state.cancel(&id, &run.run_id).unwrap();
    assert_eq!(f.wait(&id).await.status, Status::Cancelled);
    f.run(&id).await.unwrap();
    assert_ne!(f.latest(&id).unwrap().run_id, run.run_id);
    assert!(f.state.cancel(&id, &run.run_id).is_err());
    f.update(Change::Disable { id: id.clone() });
    assert_eq!(f.wait(&id).await.status, Status::Cancelled);
    f.update(Change::Master { enabled: false });
    assert_eq!(f.wait(&second).await.status, Status::Cancelled);
    assert!(f.state.quick().is_empty());
    assert!(f.run(&third).await.is_err());
    f.update(Change::Master { enabled: true });
    f.run(&third).await.unwrap();
    f.state.shutdown();
    assert_eq!(f.latest(&third).unwrap().status, Status::Cancelled);
    assert!(f.run(&third).await.is_err());
}

#[tokio::test]
async fn timeout_overrides_claim_and_start_errors_release_the_slot() {
    let f = Fixture::new();
    let id = f.powershell(
        r#"Write-Output 'ROXY {"type":"result","message":"不会出现"}'
Start-Sleep -Seconds 7"#,
        1,
    );
    f.enable(&id);
    f.run(&id).await.unwrap();
    let result = f.wait(&id).await;
    assert_eq!(result.status, Status::TimedOut);
    assert!(!result.message.contains("不会出现"));
    let absent = f.root.path().join("缺失 程序.exe");
    let bad = f.add(absent.clone(), vec![], 8);
    f.enable(&bad);
    assert!(f.run(&bad).await.unwrap_err().contains("程序"));
    assert_eq!(f.latest(&bad).unwrap().status, Status::Failed);
    fs::write(&absent, "ordinary plain text").unwrap();
    assert!(f.run(&bad).await.unwrap_err().contains("程序"));
    let invalid = Draft {
        icon: None,
        id: Some(bad.clone()),
        name: "无效目录".into(),
        program: path(&std::env::current_exe().unwrap()),
        args: vec!["--help".into()],
        cwd: Some(path(&f.root.path().join("不存在"))),
        timeout_sec: 8,
    };
    f.update(Change::Save { draft: invalid });
    assert!(f.latest(&bad).is_none());
    assert!(f.run(&bad).await.unwrap_err().contains("信任"));
    f.enable(&bad);
    assert!(f.run(&bad).await.unwrap_err().contains("工作目录"));
    let ordinary = f.add(std::env::current_exe().unwrap(), vec!["--help".into()], 8);
    f.enable(&ordinary);
    f.run(&ordinary).await.unwrap();
    let result = f.wait(&ordinary).await;
    assert_eq!(result.status, Status::Success);
    assert_eq!(result.message, "已完成");
}

/// 由开发者提供已安装解释器的位置。验收不扫描 PATH，也不安装环境或依赖。
#[tokio::test]
#[ignore = "需要指定 ROXY_TEST_PYTHON 和 ROXY_TEST_NODE 两个可执行程序绝对路径"]
async fn python_node_preserve_arguments_and_detached_helpers_survive_cancellation() {
    let python = PathBuf::from(std::env::var_os("ROXY_TEST_PYTHON").unwrap());
    let node = PathBuf::from(std::env::var_os("ROXY_TEST_NODE").unwrap());
    let f = Fixture::new();
    let cases = [
        (
            python,
            "临时 检查.py",
            vec!["-I", "-X", "utf8"],
            r#"
import os, sys, json
assert not os.environ.get('ROXY_TEST_NO_INHERIT')
assert os.getcwd() == os.path.dirname(__file__)
assert sys.argv[1:] == ['中文 空格', '', '  不修剪 ', 'a"b', 'C:\\尾部 空格\\', 'a&b|x>file', '%USERPROFILE%', '${test}']
print('ROXY '+json.dumps({'type':'result','message':'参数正确'},ensure_ascii=False), flush=True)
"#,
        ),
        (
            node.clone(),
            "临时 检查.cjs",
            vec![],
            r#"
const assert = require('node:assert/strict');
assert.equal(process.env.ROXY_TEST_NO_INHERIT, undefined);
assert.equal(process.cwd(), __dirname);
assert.deepEqual(process.argv.slice(2), ['中文 空格', '', '  不修剪 ', 'a"b', 'C:\\尾部 空格\\', 'a&b|x>file', '%USERPROFILE%', '${test}']);
console.log('ROXY '+JSON.stringify({type:'result', message:'参数正确'}));
"#,
        ),
    ];
    for (program, name, prefix, code) in cases {
        let script = f.root.path().join(name);
        fs::write(&script, code).unwrap();
        let mut args: Vec<_> = prefix.into_iter().map(str::to_owned).collect();
        args.push(path(&script));
        args.extend(
            [
                "中文 空格",
                "",
                "  不修剪 ",
                "a\"b",
                r"C:\尾部 空格\",
                "a&b|x>file",
                "%USERPROFILE%",
                "${test}",
            ]
            .map(str::to_owned),
        );
        let id = f.add(program, args, 8);
        f.enable(&id);
        f.run(&id).await.unwrap();
        let run = f.wait(&id).await;
        assert_eq!(run.message, "参数正确", "{run:?}");
    }

    // Node 在 Windows 上默认会随自身退出清理未分离的子进程。这里显式分离以模拟独立目标，
    // 保留两路写端，确保直接进程退出或取消后，宿主不会等到辅助进程关闭这些句柄。
    for mode in ["cancel", "exit"] {
        let script = f.root.path().join("临时 管道.cjs");
        fs::write(
            &script,
            r#"
const fs = require("node:fs"), mode = process.argv[2];
if (process.argv[3] === 'child') {
  fs.writeFileSync(mode+'-ready', 'ready');
  setTimeout(() => { fs.writeFileSync(mode+'-done', 'done'); }, 2400);
} else {
  const child = require('node:child_process').spawn(process.execPath,[__filename,mode,'child'],
    {windowsHide:true,detached:true,stdio:['ignore','inherit','inherit']});
  child.unref();
  if(mode === 'cancel') setTimeout(()=>{},10000);
}
"#,
        )
        .unwrap();
        let id = f.add(node.clone(), vec![path(&script), mode.into()], 10);
        f.enable(&id);
        f.run(&id).await.unwrap();
        f.wait_for_file(&format!("{mode}-ready")).await;
        if mode == "cancel" {
            f.state.cancel(&id, &f.latest(&id).unwrap().run_id).unwrap();
        }
        let result = f.wait(&id).await;
        assert_eq!(
            result.status,
            if mode == "cancel" {
                Status::Cancelled
            } else {
                Status::Success
            }
        );
        assert!(!f.root.path().join(format!("{mode}-done")).exists());
        f.wait_for_file(&format!("{mode}-done")).await;
    }
}

#[tokio::test]
async fn shutdown_stops_running_script_and_never_replays_it() {
    let f = Fixture::new();
    let id = f.powershell(
        r#"
[IO.File]::AppendAllText('entered.txt','1')
Start-Sleep -Milliseconds 950
[IO.File]::WriteAllText('late.txt','unexpected')
"#,
        8,
    );
    f.enable(&id);
    f.run(&id).await.unwrap();
    f.wait_for_file("entered.txt").await;
    f.state.shutdown();
    assert_eq!(f.latest(&id).unwrap().status, Status::Cancelled);
    let next = LocalActions::new(f.root.path());
    assert!(!next.quick()[0].running);
    assert!(next.snapshot().unwrap().actions[0].last_run.is_none());
    sleep(Duration::from_millis(1150)).await;
    assert!(!f.root.path().join("late.txt").exists());
    assert_eq!(
        fs::read_to_string(f.root.path().join("entered.txt")).unwrap(),
        "1"
    );
}

#[tokio::test]
async fn invalid_disk_state_blocks_trust_launch_and_overwrite() {
    let f = Fixture::new();
    let id = f.powershell("exit 0", 8);
    f.enable(&id);
    let path = f.root.path().join("local-actions.json");
    fs::write(&path, "not-json").unwrap();
    assert!(f.run(&id).await.is_err());
    assert!(f
        .state
        .change(
            f.state.snapshot().unwrap().revision,
            Change::Trust { id: id.clone() }
        )
        .is_err());
    let next = LocalActions::new(f.root.path());
    assert!(next.quick().is_empty());
    assert!(next.snapshot().is_err());
    assert!(next.change(0, Change::Master { enabled: true }).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "not-json");
}
