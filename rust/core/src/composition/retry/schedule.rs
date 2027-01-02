//! A decorator settles the failed stream before it consults admission, jitter or observers.
use crate::execution::retry::{ProviderRetryDelay, RetryAdmission, RetryFacts};
use std::{sync::Arc, time::Duration};

/// A scheduled provider retry. Emitted before the on-retry observer and timer.
#[derive(Clone, Copy, Debug)]
pub struct ProviderRetryScheduledInput<'a> {
    /// One-based attempt that will follow this wait. The first retry opens attempt two.
    pub next_attempt_number: u32,
    /// Provider suggestion or jittered local delay before timer rounding.
    pub delay: Duration,
    /// Code of the failed attempt.
    pub failure_code: &'a str,
}

pub(crate) type Record = Arc<dyn Fn(ProviderRetryScheduledInput<'_>) + Send + Sync>;

impl crate::run_engine::agent::ModelRequest {
    /// Observe retries for this request. No callback by default. Clones retain the callback.
    pub fn on_provider_retry(
        mut self,
        record: impl Fn(ProviderRetryScheduledInput<'_>) + Send + Sync + 'static,
    ) -> Self {
        self.retry_observer = Some(Arc::new(record));
        self
    }

    /// Publish an adapter's retry before notifying local observers or starting the timer.
    pub fn record_provider_retry(&self, event: ProviderRetryScheduledInput<'_>) {
        if let Some(record) = &self.retry_observer {
            record(event);
        }
    }
}

pub(crate) const DEFAULT_TEARDOWN_MS: u64 = 30_000;
pub(crate) const TIMEOUT_CODE: &str = "MODEL_TEARDOWN_TIMEOUT";

pub(crate) fn timeout_message(ms: f64) -> String {
    format!("retry attempt teardown exceeded {ms}ms")
}

pub(crate) enum Step {
    Aborted,
    Failed,
    Retry {
        attempt: f64,
        next: f64,
        delay: Option<f64>,
    },
}

pub(crate) fn schedule<E>(
    mut facts: RetryFacts,
    code: &str,
    suggested: impl FnOnce() -> Result<ProviderRetryDelay, E>,
) -> Result<Step, E> {
    facts.aborted |= code == "ABORTED";
    match facts.admission() {
        RetryAdmission::Aborted => Ok(Step::Aborted),
        RetryAdmission::GiveUp => Ok(Step::Failed),
        RetryAdmission::Retry => {
            let delay = match suggested()? {
                ProviderRetryDelay::GiveUp => return Ok(Step::Failed),
                ProviderRetryDelay::Requested(delay) => Some(delay),
                ProviderRetryDelay::Local => None,
            };
            let attempt = facts.retries + 1.0;
            Ok(Step::Retry {
                attempt,
                next: attempt + 1.0,
                delay,
            })
        }
    }
}
