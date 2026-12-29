use crate::execution::retry::{ProviderRetryDelay, RetryAdmission, RetryBackoff, RetryFacts, provider_retry_delay};
use serde_json::Value;

/// Bounded retry settings for a portable call. Defaults to one attempt and no retries.
#[derive(Clone, Default)]
pub struct Retry {
    /// Maximum number of sends after the first.
    pub max_retries: u32,
    /// First backoff in milliseconds before doubling.
    pub initial_delay_ms: u32,
    /// Longest permissible wait including a server-specified delay.
    pub max_delay_ms: u32,
    /// Stable model error codes eligible for another attempt.
    pub codes: Vec<String>,
}

impl Retry {
    /// Apply admission and backoff to a failed send before output is committed.
    pub(super) fn delay(&self, error: &Value, retries: u32) -> Option<u64> {
        let code = error.get("code")?.as_str()?;
        let admission = RetryFacts {
            aborted: code == "ABORTED",
            always: false,
            allowed_code: self.codes.iter().any(|value| value == code),
            retries: f64::from(retries),
            max_retries: f64::from(self.max_retries),
        };
        if admission.admission() != RetryAdmission::Retry {
            return None;
        }
        let requested = error
            .get("providerRetryAfterMs")
            .and_then(Value::as_f64)
            .unwrap_or_default();
        let max_delay = f64::from(self.max_delay_ms);
        let delay = match provider_retry_delay(false, requested, max_delay) {
            ProviderRetryDelay::GiveUp => return None,
            ProviderRetryDelay::Requested(delay) => delay,
            ProviderRetryDelay::Local => RetryBackoff {
                initial_delay: f64::from(self.initial_delay_ms),
                max_delay,
                jitter_ratio: 0.0,
            }
            .delay(f64::from(retries) + 1.0, 0.0)
            .ok()?,
        };
        Some(crate::runtime::timer_delay(delay))
    }
}
