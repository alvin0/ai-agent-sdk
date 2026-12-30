//! Admission, provider delay and deadline policy at a request retry boundary.
use super::{RetryPolicy, policy};
use crate::{agent_loop::retry, execution::retry::ProviderRetryDelay, run_engine::agent::Error};
use std::time::{Duration, SystemTime};

/// Per-outage and per-turn retry counters from the engine.
#[derive(Clone, Copy, Debug)]
pub struct RetryCounts {
    /// Number of consecutive errors including the failure under review.
    pub consecutive_failures: u32,
    /// Retries already granted in this turn.
    pub retries: u32,
}

/// Validated request policy. A model stream decorator has separate attempt counters.
#[derive(Clone)]
pub struct RequestPolicy {
    policy: RetryPolicy,
    cap: f64,
}

impl RequestPolicy {
    /// Default to three outages for bounded retries or unbounded for always mode.
    pub fn new(policy: RetryPolicy) -> Result<Self, Error> {
        policy.validate()?;
        let cap = policy.limit.map_or(f64::INFINITY, |n| retry::turn_cap(f64::from(n)));
        Ok(Self { policy, cap })
    }

    /// Bound the number of retries across every outage in the turn.
    pub fn max_retries_per_turn(&mut self, limit: u32) {
        self.cap = f64::from(limit);
    }

    /// Consult jitter only for admitted attempts and the deadline only for a proposed wait.
    pub fn delay(
        &self,
        (failure, counts): (&Error, RetryCounts),
        sample: impl FnOnce() -> Option<f64>,
        deadline: impl FnOnce() -> Option<(SystemTime, SystemTime)>,
    ) -> Option<Duration> {
        let Error::Model { code, retry_after, .. } = failure else {
            return None;
        };
        if retry::exhausted(f64::from(counts.retries), self.cap) || retry::terminal(code) {
            return None;
        }
        let schedule = &self.policy.schedule;
        let used = retry::used(f64::from(counts.consecutive_failures));
        if !schedule.eligible(code, used) {
            return None;
        }
        let local = schedule.backoff.delay(used + 1.0, sample()?).ok()?;
        let suggested = schedule.delay(retry_after.map_or(0.0, policy::ms));
        let delay = match retry::wait_ms(local, suggested) {
            ProviderRetryDelay::GiveUp => return None,
            ProviderRetryDelay::Local => local,
            ProviderRetryDelay::Requested(value) => value,
        };
        if let Some((end, now)) = deadline()
            && retry::past_deadline(0.0, delay, policy::ms(end.duration_since(now).ok()?))
        {
            return None;
        }
        Duration::try_from_secs_f64(delay / 1000.0).ok()
    }
}
