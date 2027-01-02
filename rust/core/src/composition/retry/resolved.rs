//! Borrowed view of a validated policy. No adapter or executor is required.
use super::{RetryPolicy, policy};
use crate::run_engine::agent::Error;
use std::time::Duration;

/// Exponential backoff including the maximum accepted provider delay.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedRetryBackoff {
    /// Base delay. Defaults to 500 ms.
    pub initial_delay: Duration,
    /// Upper bound. Defaults to ten seconds.
    pub max_delay: Duration,
    /// Symmetric jitter around the local delay. Defaults to 0.1.
    pub jitter_ratio: f64,
}

/// Effective settings after defaults and validation. Normal mode is the default.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ResolvedRetryPolicy<'a> {
    /// Bounded retries, subject to the failure code.
    Normal {
        /// Five retries by default, excluding the original request.
        max_retries: u32,
        /// By default empty responses, rate limits, server, timeout and transport failures.
        retryable_codes: &'a [String],
        /// Local jitter and the provider delay limit.
        backoff: ResolvedRetryBackoff,
    },
    /// Unbounded retries until cancellation.
    Always {
        /// Local jitter and the provider delay limit.
        backoff: ResolvedRetryBackoff,
    },
}

impl RetryPolicy {
    /// Check the configuration and inspect all effective fields without opening a stream.
    pub fn resolve(&self) -> Result<ResolvedRetryPolicy<'_>, Error> {
        self.validate()?;
        let raw = self.schedule.backoff;
        let backoff = ResolvedRetryBackoff {
            initial_delay: policy::duration(raw.initial_delay)?,
            max_delay: policy::duration(raw.max_delay)?,
            jitter_ratio: raw.jitter_ratio,
        };
        Ok(match self.limit {
            None => ResolvedRetryPolicy::Always { backoff },
            Some(max_retries) => ResolvedRetryPolicy::Normal {
                max_retries,
                retryable_codes: &self.schedule.retryable_codes,
                backoff,
            },
        })
    }

    /// Check code and count only. Cancellation and output commitment independently stop a stream.
    pub fn is_retryable(&self, code: &str, retries: u32) -> bool {
        self.schedule.eligible(code, f64::from(retries))
    }

    /// Compute a local delay for a one-based retry and a jitter sample in [0, 1).
    pub fn backoff_delay(&self, attempt: u32, sample: f64) -> Result<Duration, Error> {
        self.validate()?;
        let delay = self
            .schedule
            .backoff
            .delay(f64::from(attempt), sample)
            .map_err(|error| Error::config(error.to_string()))?;
        policy::duration(delay)
    }
}

impl<'a> ResolvedRetryPolicy<'a> {
    /// True only for an unbounded policy. False by default.
    pub fn is_always(self) -> bool {
        matches!(self, Self::Always { .. })
    }

    /// Retries after the initial attempt. Defaults to five. No bound in always mode.
    pub fn max_retries(self) -> Option<u32> {
        match self {
            Self::Normal { max_retries, .. } => Some(max_retries),
            Self::Always { .. } => None,
        }
    }

    /// Configured failure codes in caller order. No filter in always mode.
    pub fn retryable_codes(self) -> Option<&'a [String]> {
        match self {
            Self::Normal { retryable_codes, .. } => Some(retryable_codes),
            Self::Always { .. } => None,
        }
    }
}
