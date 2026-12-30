//! Only the host owns the futures. The engine supplies the deadline, teardown and settlement.
use super::{SessionBuilder, Task};
use crate::{Error, core::run_engine::agent::HookFrame};
use std::time::Duration;
use tokio::time::timeout;

impl SessionBuilder {
    /// Bound each turn hook separately. By default only the run deadline applies.
    pub fn hook_timeout(mut self, duration: Duration) -> Self {
        self.handlers.hook_timeout = Some(duration);
        self
    }

    /// Bound the time for a cancelled callback to settle. Defaults to thirty seconds.
    pub fn hook_teardown_timeout(mut self, duration: Duration) -> Self {
        self.handlers.hook_teardown = Some(duration);
        self
    }
}

pub(in crate::agent) fn invoke<T: Send + 'static>(
    frame: HookFrame,
    mut task: Task<Result<T, Error>>,
) -> Task<Result<T, Error>> {
    let scope = super::super::lifecycle::Scope(frame.cancel.clone());
    Box::pin(async move {
        let _scope = scope;
        let Some(limit) = frame.timeout() else {
            return task.await;
        };
        match timeout(limit, &mut task).await {
            Ok(result) => result,
            Err(_) => {
                let wait = frame.interrupt();
                let settled = timeout(wait, task).await.is_ok();
                Err(frame.expired(settled))
            }
        }
    })
}
