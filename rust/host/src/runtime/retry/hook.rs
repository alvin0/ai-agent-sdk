//! Request-level hook that can be installed directly on a session builder.
use super::{RetryPolicy, random, sleep};
pub use crate::core::composition::retry::RetryCounts;
use crate::{Cancel, Error, RequestError, RetryDecision, core::composition::retry::RequestPolicy};
use std::{
    future::Future,
    pin::Pin,
    sync::Arc,
    time::{Duration, SystemTime},
};

type Delay = Pin<Box<dyn Future<Output = ()> + Send>>;
type Wait = dyn Fn(Duration, Cancel) -> Delay + Send + Sync;

/// Policy-driven on_request_error handler. Dropping the returned future stops a pending wait.
#[derive(Clone)]
pub struct RequestRetryHook {
    policy: RequestPolicy,
    random: Arc<dyn Fn() -> Option<f64> + Send + Sync>,
    clock: Arc<dyn Fn() -> SystemTime + Send + Sync>,
    deadline: Option<Arc<dyn Fn() -> SystemTime + Send + Sync>>,
    wait: Option<Arc<Wait>>,
}

impl RequestRetryHook {
    /// Use OS randomness, a cancellable Tokio wait and no wall-clock deadline.
    pub fn new(policy: RetryPolicy) -> Result<Self, Error> {
        Ok(Self {
            policy: RequestPolicy::new(policy)?,
            random: Arc::new(|| random().ok()),
            clock: Arc::new(SystemTime::now),
            deadline: None,
            wait: None,
        })
    }

    /// Override the per-turn cap. Defaults to three outages under normal policy and no cap otherwise.
    pub fn max_retries_per_turn(mut self, limit: u32) -> Self {
        self.policy.max_retries_per_turn(limit);
        self
    }

    /// Supply a jitter sample in [0,1) for each admitted attempt.
    pub fn random(mut self, sample: impl Fn() -> f64 + Send + Sync + 'static) -> Self {
        self.random = Arc::new(move || Some(sample()));
        self
    }

    /// Set the latest permissible retry boundary. A wait must finish strictly before it.
    pub fn deadline_at(self, at: SystemTime) -> Self {
        self.deadline(move || at)
    }

    /// Resolve the deadline after computing each proposed wait.
    pub fn deadline(mut self, end: impl Fn() -> SystemTime + Send + Sync + 'static) -> Self {
        self.deadline = Some(Arc::new(end));
        self
    }

    /// Replace the wall clock used for deadline comparison.
    pub fn clock(mut self, now: impl Fn() -> SystemTime + Send + Sync + 'static) -> Self {
        self.clock = Arc::new(now);
        self
    }

    /// Replace the delay implementation. Custom waits should stop on cancellation.
    pub fn wait<F: Future<Output = ()> + Send + 'static>(
        mut self,
        wait: impl Fn(Duration, Cancel) -> F + Send + Sync + 'static,
    ) -> Self {
        self.wait = Some(Arc::new(move |delay, signal| Box::pin(wait(delay, signal))));
        self
    }

    /// Check the failure and wait for the configured delay. No wait on rejection.
    pub async fn decide(&self, failure: &Error, counts: RetryCounts, cancel: &Cancel) -> RetryDecision {
        if cancel.reason().is_some() {
            return RetryDecision::Fail;
        }
        let deadline = || self.deadline.as_ref().map(|f| (f(), (self.clock)()));
        let Some(delay) = self.policy.delay((failure, counts), || (self.random)(), deadline) else {
            return RetryDecision::Fail;
        };
        if let Some(wait) = &self.wait {
            wait(delay, cancel.clone()).await;
        } else if sleep(cancel.clone(), delay).await.is_err() {
            return RetryDecision::Fail;
        }
        if cancel.reason().is_some() {
            RetryDecision::Fail
        } else {
            RetryDecision::Retry
        }
    }

    /// Return a callback accepted by SessionBuilder::on_request_error.
    pub fn callback(
        self,
    ) -> impl Fn(RequestError) -> Pin<Box<dyn Future<Output = RetryDecision> + Send>> + Send + Sync {
        move |context| {
            let hook = self.clone();
            Box::pin(async move {
                let counts = RetryCounts {
                    consecutive_failures: context.consecutive_failures,
                    retries: context.retries,
                };
                hook.decide(&context.failure, counts, &context.cancel).await
            })
        }
    }
}
