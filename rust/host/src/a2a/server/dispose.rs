use crate::core::a2a::dispose::{DisposeReport, DisposeStatus};

use super::{AgentServer, Duration, Result, TaskStore};
impl<S: TaskStore + 'static> AgentServer<S> {
    /// Cancel all active work and wait up to the configured disposal limit. Repeated calls share one report.
    pub async fn dispose(&self) -> Result<DisposeReport> {
        let (already_disposed, pending) = {
            let mut sessions = self.sessions()?;
            let disposed = std::mem::replace(&mut sessions.disposed, true);
            let pending = sessions
                .active
                .values()
                .map(|active| {
                    let rx = active.finished.subscribe();
                    active.signal.cancel("A2A executor disposed");
                    rx
                })
                .collect::<Vec<_>>();
            (disposed, pending)
        };
        let status = *self
            .shutdown
            .get_or_init(|| async {
                let log = self.scope(&["dispose"]);
                let outcome = tokio::time::timeout(
                    Duration::from_millis(self.options.dispose_timeout_ms.into()),
                    settle(pending),
                )
                .await
                .unwrap_or(DisposeStatus::TimedOut);
                log.finish(if outcome == DisposeStatus::Disposed {
                    crate::IntegrationStatus::Success
                } else {
                    crate::IntegrationStatus::Error
                });
                outcome
            })
            .await;
        self.sessions()?.slots.clear();
        Ok(status.report(already_disposed))
    }
}

async fn settle(pending: Vec<tokio::sync::watch::Receiver<Option<super::Task>>>) -> DisposeStatus {
    for mut task in pending {
        if task.changed().await.is_err() || task.borrow().is_none() {
            return DisposeStatus::Failed;
        }
    }
    DisposeStatus::Disposed
}
