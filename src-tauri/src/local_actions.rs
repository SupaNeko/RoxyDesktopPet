//! 手动快捷动作的唯一运行入口。与聊天、学习、MCP 和外部事件服务没有依赖关系。
use crate::{
    local_action_process::{End, Process},
    local_action_store::{Action, Change, Registry, Store},
};
use serde::Serialize;
use std::{
    collections::{HashMap, VecDeque},
    path::Path,
    sync::{mpsc, Arc, Condvar, Mutex, MutexGuard},
    time::Duration,
};
use tokio::sync::oneshot;

const MAX_ACTIVE: usize = 2;
const MAX_NOTICES: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Status {
    Running,
    Success,
    Failed,
    Cancelled,
    TimedOut,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Run {
    pub run_id: String,
    pub status: Status,
    pub message: String,
    pub exit_code: Option<i32>,
    started_at: i64,
    finished_at: Option<i64>,
}

impl Run {
    fn new() -> Self {
        Self {
            run_id: uuid::Uuid::new_v4().to_string(),
            status: Status::Running,
            message: "正在启动".into(),
            exit_code: None,
            started_at: chrono::Utc::now().timestamp_millis(),
            finished_at: None,
        }
    }

    fn finish(&mut self, end: End) {
        self.finished_at = Some(chrono::Utc::now().timestamp_millis());
        (self.status, self.message, self.exit_code) = match end {
            End::Exited(0, result) => (
                Status::Success,
                result.unwrap_or_else(|| "已完成".into()),
                Some(0),
            ),
            End::Exited(code, _) => (
                Status::Failed,
                format!("执行失败，退出码 {code}"),
                Some(code),
            ),
            End::Failed(error) => (Status::Failed, error, None),
            End::Cancelled => (Status::Cancelled, "已取消".into(), None),
            End::TimedOut => (Status::TimedOut, "执行超时，已停止".into(), None),
        };
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Phase {
    Started,
    Progress,
    Finished,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Notice {
    pub run_id: String,
    name: String,
    pub phase: Phase,
    pub message: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Entry {
    #[serde(flatten)]
    pub action: Action,
    pub last_run: Option<Run>,
}

#[derive(Serialize)]
pub(super) struct Snapshot {
    pub revision: u64,
    pub enabled: bool,
    pub actions: Vec<Entry>,
}

#[derive(Serialize)]
pub(super) struct QuickAction {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub running: bool,
}

struct Active {
    run_id: String,
    stop: Option<mpsc::Sender<()>>,
}

impl Active {
    fn cancel(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}

struct Book {
    registry: Result<Registry, String>,
    revision: u64,
    active: HashMap<String, Active>,
    latest: HashMap<String, Run>,
    notices: VecDeque<Notice>,
    closing: bool,
}

impl Book {
    fn config(&self) -> Result<&Registry, String> {
        self.registry.as_ref().map_err(Clone::clone)
    }

    fn publish(&mut self, id: &str, phase: Phase) {
        if self.closing {
            return;
        }
        let Some(run) = self.latest.get(id) else {
            return;
        };
        let Ok(action) = self.config().and_then(|registry| registry.find(id)) else {
            return;
        };
        let mut notice = Notice {
            run_id: run.run_id.clone(),
            name: action.name.clone(),
            phase,
            message: run.message.clone(),
        };
        // WebView 休眠期间一个任务至多保留一条消息。若从未显示过启动，最新进度仍可作为首条提示。
        if let Some(index) = self
            .notices
            .iter()
            .position(|item| item.run_id == notice.run_id)
        {
            if self.notices[index].phase == Phase::Started && phase == Phase::Progress {
                notice.phase = Phase::Started;
            }
            self.notices.remove(index);
        }
        if self.notices.len() >= MAX_NOTICES {
            self.notices.pop_front();
        }
        self.notices.push_back(notice);
    }
}

struct Shared {
    store: Store,
    book: Mutex<Book>,
    idle: Condvar,
}

#[derive(Clone)]
pub(super) struct LocalActions(Arc<Shared>);

struct Ticket {
    action: Action,
    run_id: String,
    stop: mpsc::Receiver<()>,
}

impl LocalActions {
    pub fn new(data_root: &Path) -> Self {
        let store = Store::new(data_root);
        let book = Book {
            registry: store.load(),
            revision: 0,
            active: HashMap::new(),
            latest: HashMap::new(),
            notices: VecDeque::new(),
            closing: false,
        };
        Self(Arc::new(Shared {
            store,
            book: Mutex::new(book),
            idle: Condvar::new(),
        }))
    }

    fn lock(&self) -> MutexGuard<'_, Book> {
        self.0.book.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn snapshot(&self) -> Result<Snapshot, String> {
        let book = self.lock();
        let config = book.config()?;
        let actions = config
            .actions
            .iter()
            .map(|action| Entry {
                action: action.clone(),
                last_run: book.latest.get(&action.id).cloned(),
            })
            .collect();
        Ok(Snapshot {
            revision: book.revision,
            enabled: config.enabled,
            actions,
        })
    }

    /// 桌宠只需要决定是否显示书和面板大小，不传递任何脚本信息。
    pub fn quick_count(&self) -> usize {
        let book = self.lock();
        book.config()
            .ok()
            .filter(|config| config.enabled && !book.closing)
            .map_or(0, |config| {
                config
                    .actions
                    .iter()
                    .filter(|action| action.enabled)
                    .count()
            })
    }

    pub fn quick(&self) -> Vec<QuickAction> {
        let book = self.lock();
        let Ok(config) = book.config() else {
            return Vec::new();
        };
        if !config.enabled || book.closing {
            return Vec::new();
        }
        let mut actions: Vec<_> = config.actions.iter().filter(|a| a.enabled).collect();
        actions.sort_by_key(|a| !a.pinned);
        actions
            .into_iter()
            .map(|a| QuickAction {
                id: a.id.clone(),
                name: a.name.clone(),
                icon: a.icon.clone(),
                running: book.active.contains_key(&a.id),
            })
            .collect()
    }

    pub fn take_notices(&self) -> Vec<Notice> {
        self.lock().notices.drain(..).collect()
    }

    pub fn change(&self, revision: u64, change: Change) -> Result<(), String> {
        let mut book = self.lock();
        if book.closing {
            return Err("桌宠正在退出".into());
        }
        if book.revision != revision {
            return Err("登记内容已变化，请重新核对后再操作".into());
        }
        let config = book.config()?;
        let edited = match &change {
            Change::Save { draft } => draft.id.clone(),
            Change::Remove { id } => Some(id.clone()),
            _ => None,
        };
        let next = config.changed(change, |id| book.active.contains_key(id))?;
        // 只核对本次编辑的目标，避免逐项在新旧登记簿中重复查找。
        let discard = edited.filter(|id| {
            !matches!((config.find(id), next.find(id)), (Ok(old), Ok(new)) if old.same_target(new))
        });
        // 先通知停止。即使此时目录变为只读，正在执行的进程也能收到取消信号。
        for (id, active) in &mut book.active {
            if !next.enabled || !next.find(id).is_ok_and(|action| action.enabled) {
                active.cancel();
            }
        }
        self.0.store.check_current(book.config()?)?;
        self.0.store.save(&next)?;
        if let Some(id) = discard {
            if let Some(run) = book.latest.remove(&id) {
                book.notices.retain(|n| n.run_id != run.run_id);
            }
        }
        book.registry = Ok(next);
        book.revision += 1;
        Ok(())
    }

    /// 权限和并发检查与占用名额必须在同一次加锁内完成。前端没有机会传入或重写参数。
    fn reserve(&self, id: &str) -> Result<Ticket, String> {
        let mut book = self.lock();
        if book.closing {
            return Err("桌宠正在退出".into());
        }
        let config = book.config()?;
        if !config.enabled {
            return Err("请先在设置中打开本地插件总开关".into());
        }
        let action = config.find(id)?;
        if !action.enabled {
            return Err("请先在设置中确认信任并启用此动作".into());
        }
        if book.active.contains_key(id) {
            return Err("这个动作正在运行".into());
        }
        if book.active.len() >= MAX_ACTIVE {
            return Err("已有两个动作在运行，请稍后再试".into());
        }
        self.0.store.check_current(config)?;
        let action = action.clone();
        let run = Run::new();
        let (send, stop) = mpsc::channel();
        let ticket = Ticket {
            action,
            run_id: run.run_id.clone(),
            stop,
        };
        book.active.insert(
            id.to_owned(),
            Active {
                run_id: run.run_id.clone(),
                stop: Some(send),
            },
        );
        book.latest.insert(id.to_owned(), run);
        Ok(ticket)
    }

    pub fn cancel(&self, id: &str, run_id: &str) -> Result<(), String> {
        let mut book = self.lock();
        let active = book
            .active
            .get_mut(id)
            .filter(|active| active.run_id == run_id)
            .ok_or("这次运行已经结束，请刷新后重试")?;
        active.cancel();
        if let Some(run) = book.latest.get_mut(id) {
            run.message = "正在取消".into();
        }
        Ok(())
    }

    fn progress(&self, id: &str, run_id: &str, phase: Phase, message: String) -> bool {
        let mut book = self.lock();
        if !book
            .active
            .get(id)
            .is_some_and(|a| a.run_id == run_id && a.stop.is_some())
        {
            return false;
        }
        if let Some(run) = book.latest.get_mut(id) {
            run.message = message;
        }
        book.publish(id, phase);
        true
    }

    /// 同一把锁判定取消与退出谁先发生，移除名额后，迟到的消息和旧的取消请求都会失效。
    fn finish(&self, id: &str, run_id: &str, end: End) -> bool {
        let mut book = self.lock();
        let Some(active) = book.active.get(id).filter(|a| a.run_id == run_id) else {
            return false;
        };
        let end = if active.stop.is_none() {
            End::Cancelled
        } else {
            end
        };
        if let Some(run) = book.latest.get_mut(id) {
            run.finish(end);
        }
        book.active.remove(id);
        book.publish(id, Phase::Finished);
        self.0.idle.notify_all();
        !book.closing
    }

    /// 只等启动确认。窗口隐藏或 IPC 接收端关闭不改变任务寿命，两个进程各用独立工作线程。
    pub async fn start(
        &self,
        id: String,
        notify: impl Fn(Phase) + Send + 'static,
    ) -> Result<(), String> {
        let state = self.clone();
        let (ready, accepted) = oneshot::channel();
        tokio::task::spawn_blocking(move || {
            let Ticket {
                action,
                run_id,
                stop,
            } = match state.reserve(&id) {
                Ok(ticket) => ticket,
                Err(e) => {
                    let _ = ready.send(Err(e));
                    return;
                }
            };
            let mut ready = Some(ready);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if stop.try_recv().is_ok() {
                    return End::Cancelled;
                }
                let process = match Process::launch(&action) {
                    Ok(process) => process,
                    Err(e) => return End::Failed(e),
                };
                if !state.progress(&id, &run_id, Phase::Started, "已启动".into()) {
                    return End::Cancelled;
                }
                notify(Phase::Started);
                if let Some(sender) = ready.take() {
                    let _ = sender.send(Ok(()));
                }
                process.monitor(
                    Duration::from_secs(action.timeout_sec.into()),
                    stop,
                    |message| {
                        if state.progress(&id, &run_id, Phase::Progress, message) {
                            notify(Phase::Progress);
                        }
                    },
                )
            }))
            .unwrap_or_else(|_| End::Failed("动作执行异常，请检查登记内容".into()));
            let error = match &result {
                End::Failed(reason) => Some(reason.clone()),
                _ => None,
            };
            if state.finish(&id, &run_id, result) {
                notify(Phase::Finished);
            }
            if let Some(sender) = ready {
                let _ = sender.send(Err(error.unwrap_or_else(|| "启动已取消".into())));
            }
        });
        accepted.await.map_err(|_| "启动动作的工作线程已退出")?
    }

    /// 退出期间拒绝新的运行，等待直接子进程和管道回收。工作线程收到停止信号后不会再发送界面事件。
    pub fn shutdown(&self) {
        let mut book = self.lock();
        book.closing = true;
        for run in book.active.values_mut() {
            run.cancel();
        }
        while !book.active.is_empty() {
            book = self.0.idle.wait(book).unwrap_or_else(|e| e.into_inner());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_action_store::Draft;

    #[test]
    fn late_output_and_duplicate_terminal_cannot_update_another_run() {
        let dir = tempfile::tempdir().unwrap();
        let state = LocalActions::new(dir.path());
        state
            .change(
                0,
                Change::Save {
                    draft: Draft {
                        name: "竞态验收".into(),
                        icon: None,
                        id: None,
                        program: r"D:\示例.exe".into(),
                        args: vec![],
                        cwd: None,
                        timeout_sec: 10,
                    },
                },
            )
            .unwrap();
        let id = state.snapshot().unwrap().actions[0].action.id.clone();
        state.change(1, Change::Trust { id: id.clone() }).unwrap();
        state.change(2, Change::Master { enabled: true }).unwrap();
        // 直接驱动状态机，不创建进程，覆盖实际调度中很难稳定复现的交错次序。
        let first = state.reserve(&id).unwrap();
        assert!(state.progress(&id, &first.run_id, Phase::Started, "启动".into()));
        assert!(state.finish(&id, &first.run_id, End::TimedOut));
        assert!(!state.finish(&id, &first.run_id, End::Exited(0, Some("迟到结果".into()))));
        let notices = state.take_notices();
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].phase, Phase::Finished);
        assert!(notices[0].message.contains("超时"));
        let next = state.reserve(&id).unwrap();
        assert!(!state.progress(&id, &first.run_id, Phase::Progress, "迟到进度".into()));
        assert!(!state.finish(&id, &first.run_id, End::Cancelled));
        assert!(state.cancel(&id, &first.run_id).is_err());
        assert!(state.quick()[0].running);
        assert!(state.take_notices().is_empty());
        state.cancel(&id, &next.run_id).unwrap();
        assert!(!state.progress(&id, &next.run_id, Phase::Progress, "取消后进度".into()));
        assert!(state.finish(&id, &next.run_id, End::Exited(0, Some("取消后结果".into()))));
        let last = state.take_notices();
        assert_eq!(last.len(), 1);
        assert_eq!(last[0].message, "已取消");
    }
}
