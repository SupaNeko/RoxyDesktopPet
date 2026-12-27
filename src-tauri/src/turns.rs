//! 主会话的并发控制。低优先级生成没有外部写操作，可以在用户开口或提醒到期时取消。
use std::future::Future;
use tokio::sync::{watch, Mutex, MutexGuard};

pub struct ConversationState {
    turn: Mutex<()>,
    interrupt: watch::Sender<()>,
}

impl Default for ConversationState {
    fn default() -> Self {
        Self {
            turn: Mutex::new(()),
            interrupt: watch::channel(()).0,
        }
    }
}

impl ConversationState {
    pub async fn interactive(&self) -> MutexGuard<'_, ()> {
        self.interrupt.send_replace(());
        self.turn.lock().await
    }

    /// 到期先中断低优先级生成。交互繁忙或用户随后开口时，调用方用本地文案立即投递。
    pub async fn reminder<T>(
        &self,
        work: impl Future<Output = Result<T, String>>,
    ) -> Result<T, String> {
        self.interrupt.send_replace(());
        self.background(work)
            .await?
            .ok_or_else(|| "主会话繁忙".to_string())
    }

    /// 低优先级任务不在互斥锁前排队，避免对话结束后补发过时内容。
    pub async fn background<T>(
        &self,
        work: impl Future<Output = Result<T, String>>,
    ) -> Result<Option<T>, String> {
        let mut interrupt = self.interrupt.subscribe();
        let Ok(_guard) = self.turn.try_lock() else {
            return Ok(None);
        };
        tokio::select! {
            biased;
            _ = interrupt.changed() => Ok(None),
            result = work => result.map(Some),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Duration;

    #[tokio::test]
    async fn user_cancels_background_and_reminders_can_fall_back_immediately() {
        let state = Arc::new(ConversationState::default());
        let worker = state.clone();
        let (started, ready) = tokio::sync::oneshot::channel();
        let job = tokio::spawn(async move {
            worker
                .background(async {
                    started.send(()).unwrap();
                    std::future::pending::<Result<(), String>>().await
                })
                .await
        });
        ready.await.unwrap();
        let _turn = tokio::time::timeout(Duration::from_secs(1), state.interactive())
            .await
            .unwrap();
        assert!(job.await.unwrap().unwrap().is_none());
        assert!(state.reminder(async { Ok(1) }).await.is_err());
        assert!(state.background(async { Ok(1) }).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn incoming_chat_does_not_wait_for_reminder_wording() {
        let state = Arc::new(ConversationState::default());
        let worker = state.clone();
        let (started, ready) = tokio::sync::oneshot::channel();
        let draft = tokio::spawn(async move {
            worker
                .reminder(async {
                    started.send(()).unwrap();
                    std::future::pending::<Result<(), String>>().await
                })
                .await
        });
        ready.await.unwrap();
        let _turn = tokio::time::timeout(Duration::from_secs(1), state.interactive())
            .await
            .unwrap();
        assert_eq!(draft.await.unwrap().unwrap_err(), "主会话繁忙");
    }

    #[tokio::test]
    async fn idle_jobs_run_and_release_the_turn_after_failure() {
        let state = ConversationState::default();
        assert!(state
            .background(async { Err::<(), _>("模拟错误".into()) })
            .await
            .is_err());
        assert_eq!(state.background(async { Ok(3) }).await.unwrap(), Some(3));
    }
}
