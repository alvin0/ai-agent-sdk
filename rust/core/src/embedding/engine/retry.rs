use super::{EmbeddingError, ProviderError};
use crate::execution::retry::{ProviderRetryDelay, RetryAdmission, RetryBackoff, RetryFacts, provider_retry_delay};

/// Per-batch retry settings. The send itself counts as attempt one.
#[derive(Clone, Debug)]
pub struct RetryPolicy {
    /// Maximum number of retries (five by default). None retries all failure codes except cancellation.
    pub max_retries: Option<u64>,
    /// Codes eligible in bounded mode.
    pub retryable_codes: Vec<String>,
    /// First exponential delay, cap and jitter. Set both delays to zero for immediate retries.
    pub backoff: RetryBackoff,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_retries: Some(5),
            retryable_codes: crate::runtime::config::DEFAULT_CODES
                .iter()
                .map(|s| String::from(*s))
                .collect(),
            backoff: RetryBackoff {
                initial_delay: 500.0,
                max_delay: 10_000.0,
                jitter_ratio: 0.1,
            },
        }
    }
}

/// Retry admission outcome. Sampling random data is a host effect.
#[derive(Debug, PartialEq)]
pub enum Recovery {
    /// Propagate the failure.
    Stop,
    /// Ask for a fresh jitter draw.
    Sample,
    /// Schedule the provider's requested delay.
    Wait(f64),
}

impl RetryPolicy {
    /// A normal policy tests the code list even when the delay or retry budget is zero.
    /// Only the absence of a filter selects unconditional retry.
    pub fn from_provider(backoff: RetryBackoff, codes: Option<Vec<String>>, limit: Option<u64>) -> Self {
        Self {
            max_retries: codes.as_ref().map(|_| limit.unwrap_or(0)),
            retryable_codes: codes.unwrap_or_default(),
            backoff,
        }
    }

    pub(super) fn validate(&self) -> Result<(), EmbeddingError> {
        let RetryBackoff {
            initial_delay,
            max_delay,
            jitter_ratio,
        } = self.backoff;
        if !(initial_delay >= 0.0 && initial_delay <= max_delay && max_delay <= 2_147_483_647.0)
            || !(0.0..=1.0).contains(&jitter_ratio)
        {
            return Err(EmbeddingError::Configuration("invalid embedding retry backoff".into()));
        }
        Ok(())
    }

    /// Guard the standalone retry ledger before attempting a batch.
    pub fn admit(batch: &str, succeeded: bool, cancelled: bool) -> Result<(), EmbeddingError> {
        if succeeded {
            return Err(EmbeddingError::Configuration(format!(
                "embedding batch {batch} already succeeded and must not be dispatched again"
            )));
        }
        if cancelled {
            return Err(EmbeddingError::Cancelled(super::Cancellation::Dispatch(Vec::new())));
        }
        Ok(())
    }

    /// Decide whether a failure admits another send, respecting provider delay precedence.
    pub fn recover(&self, failure: &mut ProviderError, attempt: u32, cancelled: bool) -> Recovery {
        let always = self.max_retries.is_none();
        let allowed_code = self.retryable_codes.contains(&failure.code);
        let aborted = cancelled || matches!(failure.code.as_str(), "ABORTED" | crate::embedding::errors::ABORTED);
        failure.retryable = !aborted && (always || allowed_code);
        let facts = RetryFacts {
            aborted,
            always,
            allowed_code,
            retries: f64::from(attempt.saturating_sub(1)),
            max_retries: self
                .max_retries
                .and_then(|n| serde_json::Number::from(n).as_f64())
                .unwrap_or_default(),
        };
        if facts.admission() != RetryAdmission::Retry {
            return Recovery::Stop;
        }
        let requested = failure.retry_after_ms.unwrap_or(0.0);
        match provider_retry_delay(always, requested, self.backoff.max_delay) {
            ProviderRetryDelay::GiveUp => Recovery::Stop,
            ProviderRetryDelay::Local => Recovery::Sample,
            ProviderRetryDelay::Requested(delay) => Recovery::Wait(delay),
        }
    }
}
