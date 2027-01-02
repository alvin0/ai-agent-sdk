//! Apply a reusable retry policy to any model without buffering visible output.
mod hook;
pub use crate::core::composition::retry::{
    ProviderRetryScheduledInput, ResolvedRetryBackoff, ResolvedRetryPolicy, RetryAttempt, RetryPolicy,
};
use crate::{
    Cancel, Error, Model, ModelRequest, ModelStream,
    core::composition::retry::{Retrying, Wait},
};
pub use hook::{RequestRetryHook, RetryCounts};
use std::time::Duration;

/// A provider decorator with independent retry state per call. Cancelling or
/// dropping a run interrupts backoff. Dropping its stream closes an attempt.
#[derive(Clone)]
pub struct RetryModel(Retrying);

impl RetryModel {
    /// Install a validated policy using OS randomness and a cancellable Tokio timer.
    pub fn new(provider: impl Model + 'static, policy: RetryPolicy) -> Result<Self, Error> {
        Retrying::new(provider, policy, random, sleep).map(Self)
    }

    /// Wait for an unsuccessful attempt's async teardown for at most this long.
    /// Defaults to 30 seconds. Zero is invalid. Cancellation also interrupts the wait.
    pub fn teardown_timeout(self, timeout: Duration) -> Result<Self, Error> {
        self.0.teardown_timeout(timeout).map(Self)
    }

    /// Supply local jitter samples in [0, 1) instead of OS randomness.
    pub fn random(self, random: impl Fn() -> f64 + Send + Sync + 'static) -> Self {
        Self(self.0.random(random))
    }

    /// Notify just before each wait. No callback by default. A callback error is ignored.
    pub fn on_retry(self, notify: impl Fn(RetryAttempt<'_>) -> Result<(), String> + Send + Sync + 'static) -> Self {
        Self(self.0.on_retry(notify))
    }
}

use super::{ModelDiscovery, ResolvedModelInfo};
impl Model for RetryModel {
    fn list_models(&self, provider: String, cancel: Cancel) -> ModelDiscovery<Vec<ResolvedModelInfo>> {
        self.0.list_models(provider, cancel)
    }

    fn resolve_model(&self, provider: String, id: String, cancel: Cancel) -> ModelDiscovery<ResolvedModelInfo> {
        self.0.resolve_model(provider, id, cancel)
    }

    fn input_modalities(&self, model: &str) -> Option<&[crate::InputModality]> {
        self.0.input_modalities(model)
    }

    fn stream(&self, request: ModelRequest) -> ModelStream {
        self.0.stream(request)
    }
}

fn random() -> Result<f64, Error> {
    let mut sample = [0; 4];
    getrandom::fill(&mut sample).map_err(|error| Error::host(error.to_string()))?;
    Ok(f64::from(u32::from_ne_bytes(sample)) / (f64::from(u32::MAX) + 1.0))
}

fn sleep(cancel: Cancel, delay: Duration) -> Wait {
    Box::pin(async move {
        tokio::select! {
            reason=cancel.cancelled()=>Err(Error::Cancelled{reason:reason.to_owned()}),
            ()=tokio::time::sleep(delay)=>Ok(()),
        }
    })
}
