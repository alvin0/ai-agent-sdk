use crate::core::a2a::dispose::{DisposeReport, DisposeStatus};

use super::{AgentServer, Duration, Result, TaskStore};
impl<S: TaskStore + 'static> AgentServer<S> {
    /// Cancel all active work and wait up to the configured disposal limit. Repeated calls share one report.
    pub async fn dispose(&self) -> Result<DisposeReport> {
        let (already_disposed, pending, openings) = {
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
            let openings = sessions
                .slots
                .values()
                .map(|slot| slot.session.clone())
                .collect::<Vec<_>>();
            (disposed, pending, openings)
        };
        let status = *self
            .shutdown
            .get_or_init(|| async {
                let log = self.scope(&["dispose"]);
                let outcome = tokio::time::timeout(
                    Duration::from_millis(self.options.dispose_timeout_ms.into()),
                    async move {
                        let (status, ()) = tokio::join!(settle(pending), settle_openings(openings));
                        status
                    },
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
        let slots = std::mem::take(&mut self.sessions()?.slots);
        drop(slots);
        Ok(status.report(already_disposed))
    }
}

async fn settle_openings(openings: Vec<super::SessionCell>) {
    use std::task::Poll;
    let mut waits = openings
        .into_iter()
        .map(|cell| Box::pin(async move { cell.lock().await.settle().await }))
        .collect::<Vec<_>>();
    std::future::poll_fn(move |cx| {
        waits.retain_mut(|wait| wait.as_mut().poll(cx).is_pending());
        if waits.is_empty() {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
}

async fn settle(pending: Vec<tokio::sync::watch::Receiver<Option<super::Task>>>) -> DisposeStatus {
    for mut task in pending {
        if task.changed().await.is_err() || task.borrow().is_none() {
            return DisposeStatus::Failed;
        }
    }
    DisposeStatus::Disposed
}
