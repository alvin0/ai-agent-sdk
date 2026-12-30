//! Retry admission and backoff for both adapter streams.
use crate::{
    execution::retry::{ProviderRetryDelay, RetryAdmission, RetryBackoff, RetryFacts, provider_retry_delay},
    run_engine::agent::Error,
    runtime::config::{self, DEFAULT_CODES, DEFAULT_RETRIES, INITIAL_MS, JITTER, MAX_MS},
};
use std::{collections::HashSet, time::Duration};

#[derive(Clone)]
pub(crate) struct Schedule {
    pub(crate) always: bool,
    pub(crate) max_retries: f64,
    pub(crate) retryable_codes: Vec<String>,
    pub(crate) backoff: RetryBackoff,
}

impl Schedule {
    pub(crate) fn admission(&self, code: &str, aborted: bool, retries: f64) -> RetryAdmission {
        self.check(code, aborted || code == "ABORTED", retries)
    }

    pub(super) fn eligible(&self, code: &str, retries: f64) -> bool {
        self.check(code, false, retries) == RetryAdmission::Retry
    }

    fn check(&self, code: &str, aborted: bool, retries: f64) -> RetryAdmission {
        RetryFacts {
            aborted,
            always: self.always,
            allowed_code: self.retryable_codes.iter().any(|known| known == code),
            retries,
            max_retries: self.max_retries,
        }
        .admission()
    }

    pub(crate) fn delay(&self, requested: f64) -> ProviderRetryDelay {
        provider_retry_delay(self.always, requested, self.backoff.max_delay)
    }
}

/// Reusable retry settings. The default is five retries after the original call.
#[derive(Clone)]
pub struct RetryPolicy {
    pub(super) limit: Option<u32>,
    pub(super) reasoning: u32,
    pub(super) schedule: Schedule,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self::normal(DEFAULT_RETRIES)
    }
}

impl RetryPolicy {
    /// Retry up to `limit` times on empty replies, rate limits, server, timeout and transport failures.
    pub fn normal(limit: u32) -> Self {
        Self {
            limit: Some(limit),
            reasoning: 0,
            schedule: Schedule {
                always: false,
                max_retries: f64::from(limit),
                retryable_codes: DEFAULT_CODES.iter().copied().map(String::from).collect(),
                backoff: RetryBackoff {
                    initial_delay: f64::from(INITIAL_MS),
                    max_delay: f64::from(MAX_MS),
                    jitter_ratio: JITTER,
                },
            },
        }
    }

    /// Retry every model error until cancellation. Every Rust model request carries a cancel handle.
    pub fn always() -> Self {
        let mut policy = Self::normal(0);
        policy.schedule.always = true;
        policy.limit = None;
        policy
    }

    /// Keep reasoning provisional until output or EOF. Disabled by default.
    /// Pass None for the SDK's 4096-chunk ceiling. Exceeding it releases the
    /// held chunks in order and prevents further retries for this request.
    pub fn buffer_reasoning_prefix(mut self, limit: Option<std::num::NonZeroU32>) -> Self {
        self.reasoning = limit.map_or(crate::retry_stream::DEFAULT_PREFIX, std::num::NonZeroU32::get);
        self
    }

    /// Replace the eligible codes for bounded retries. Ignored in always mode.
    pub fn retryable_codes(mut self, codes: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.schedule.retryable_codes = codes.into_iter().map(Into::into).collect();
        self
    }

    /// Set exponential backoff. Defaults to 500 ms initially, at most 10 s, with 10 percent jitter.
    pub fn backoff(mut self, initial: Duration, maximum: Duration, jitter_ratio: f64) -> Self {
        self.schedule.backoff = RetryBackoff {
            initial_delay: ms(initial),
            max_delay: ms(maximum),
            jitter_ratio,
        };
        self
    }

    pub(super) fn validate(&self) -> Result<(), Error> {
        let codes = &self.schedule.retryable_codes;
        if !self.schedule.always {
            let mut seen = HashSet::new();
            if codes.is_empty() || codes.iter().any(|code| code.is_empty() || !seen.insert(code)) {
                return Err(Error::config("retryable codes must be distinct, non-empty strings"));
            }
        }
        let backoff = self.schedule.backoff;
        config::validate_backoff(backoff.initial_delay, backoff.max_delay, Some(backoff.jitter_ratio))
            .map_err(|error| Error::config(format!("retry.backoff.{error}")))?;
        Ok(())
    }
}

pub(super) fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}
