//! Clock policy for the active model request. The host only performs waits.
use serde::{Deserialize, Serialize};

const MAX_DELAY: u32 = 2_147_483_647;
const DEFAULT_IDLE: u32 = 600_000;

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine) struct Limits {
    total_ms: Option<u32>,
    #[serde(default = "default_idle")]
    idle_ms: u32,
}

impl Limits {
    pub(super) fn from_durations(
        total: Option<std::time::Duration>,
        idle: Option<std::time::Duration>,
    ) -> Option<Self> {
        let millis = |d: std::time::Duration| u32::try_from(d.as_nanos().div_ceil(1_000_000)).ok();
        let limits = Self {
            total_ms: match total {
                Some(value) => Some(millis(value)?),
                None => None,
            },
            idle_ms: match idle {
                Some(value) => millis(value)?,
                None => DEFAULT_IDLE,
            },
        };
        limits.valid().then_some(limits)
    }

    pub(super) fn valid(self) -> bool {
        self.total_ms.is_none_or(|value| (1..=MAX_DELAY).contains(&value)) && (1..=MAX_DELAY).contains(&self.idle_ms)
    }

    pub(super) fn first_delay(self) -> f64 {
        f64::from(self.total_ms.map_or(self.idle_ms, |total| total.min(self.idle_ms)))
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            total_ms: None,
            idle_ms: DEFAULT_IDLE,
        }
    }
}

const fn default_idle() -> u32 {
    DEFAULT_IDLE
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(transparent)]
pub(super) struct WaitId(u32);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Cause {
    Total,
    Idle,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub(super) enum Wait {
    Arm { id: WaitId, delay_ms: f64 },
    TimedOut { cause: Cause, limit_ms: u32 },
    Stale,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Fault {
    InvalidLimit,
    InvalidSample,
    Exhausted,
}

pub(super) struct ModelTimers {
    limits: Limits,
    started_at: f64,
    wait: Option<(WaitId, f64)>,
    next_wait: u32,
}

impl ModelTimers {
    pub(super) fn new(limits: Limits, started_at: f64) -> Result<Self, Fault> {
        if !limits.valid() {
            return Err(Fault::InvalidLimit);
        }
        validate_time(started_at)?;
        Ok(Self {
            limits,
            started_at,
            wait: None,
            next_wait: 0,
        })
    }

    pub(super) fn register_wait(&mut self, now: f64) -> Result<WaitId, Fault> {
        self.elapsed(now)?;
        let id = WaitId(self.next_wait);
        self.next_wait = self.next_wait.checked_add(1).ok_or(Fault::Exhausted)?;
        self.wait = Some((id, now));
        Ok(id)
    }

    #[cfg(test)]
    pub(super) fn started_waiting(&mut self, now: f64) -> Result<Wait, Fault> {
        let id = self.register_wait(now)?;
        self.woke(id, now)
    }

    pub(super) const fn started_at(&self) -> f64 {
        self.started_at
    }

    pub(super) fn next_delay(&self, now: f64) -> Result<f64, Fault> {
        let elapsed = self.elapsed(now)?;
        let idle = f64::from(self.limits.idle_ms);
        Ok(self
            .limits
            .total_ms
            .map_or(idle, |total| idle.min(f64::from(total) - elapsed))
            .max(0.0)
            .ceil())
    }

    #[cfg(test)]
    pub(super) fn completed_read(&mut self, id: WaitId) -> bool {
        if self.wait.is_some_and(|(current, _)| id == current) {
            self.wait = None;
            true
        } else {
            false
        }
    }

    pub(super) fn woke(&mut self, id: WaitId, now: f64) -> Result<Wait, Fault> {
        let Some((current, opened)) = self.wait else {
            return Ok(Wait::Stale);
        };
        if id != current {
            return Ok(Wait::Stale);
        }
        let elapsed = self.elapsed(now)?;
        if now < opened {
            return Err(Fault::InvalidSample);
        }
        let timeout = self.limits.total_ms;
        let total_remaining = timeout.map_or(f64::INFINITY, |delay| f64::from(delay) - elapsed);
        let idle_remaining = f64::from(self.limits.idle_ms) - (now - opened);
        if idle_remaining > 0.0 && total_remaining > 0.0 {
            return Ok(Wait::Arm {
                id,
                delay_ms: idle_remaining.min(total_remaining).ceil(),
            });
        }
        let (cause, limit_ms) = match timeout.filter(|_| total_remaining <= 0.0 && total_remaining <= idle_remaining) {
            Some(limit) => (Cause::Total, limit),
            None => (Cause::Idle, self.limits.idle_ms),
        };
        self.wait = None;
        Ok(Wait::TimedOut { cause, limit_ms })
    }

    fn elapsed(&self, now: f64) -> Result<f64, Fault> {
        validate_time(now)?;
        if now < self.started_at {
            return Err(Fault::InvalidSample);
        }
        Ok(now - self.started_at)
    }
}

fn validate_time(value: f64) -> Result<(), Fault> {
    if value.is_finite() && value >= 0.0 {
        Ok(())
    } else {
        Err(Fault::InvalidSample)
    }
}

#[cfg(test)]
mod tests {
    use super::{Cause, Fault, Limits, ModelTimers, Wait, WaitId};

    #[test]
    fn idle_timer_resets_with_a_read_while_total_timer_retains_the_request_origin() -> Result<(), Fault> {
        let mut timers = ModelTimers::new(
            Limits {
                idle_ms: 3,
                total_ms: Some(5),
            },
            2.0,
        )?;
        assert_eq!(
            timers.started_waiting(2.0)?,
            Wait::Arm {
                id: WaitId(0),
                delay_ms: 3.0
            }
        );
        assert!(timers.completed_read(WaitId(0)));
        assert_eq!(
            timers.started_waiting(4.5)?,
            Wait::Arm {
                id: WaitId(1),
                delay_ms: 3.0
            }
        );
        assert_eq!(timers.woke(WaitId(0), 5.0)?, Wait::Stale);
        assert_eq!(
            timers.woke(WaitId(1), 7.0)?,
            Wait::TimedOut {
                cause: Cause::Total,
                limit_ms: 5
            }
        );
        assert_eq!(timers.woke(WaitId(1), 8.0)?, Wait::Stale);
        Ok(())
    }

    #[test]
    fn earlier_idle_expiry_wins_if_both_timers_wake_late() -> Result<(), Fault> {
        let mut timers = ModelTimers::new(
            Limits {
                idle_ms: 2,
                total_ms: Some(5),
            },
            2.0,
        )?;
        timers.started_waiting(2.0)?;
        assert_eq!(
            timers.woke(WaitId(0), 7.5)?,
            Wait::TimedOut {
                cause: Cause::Idle,
                limit_ms: 2
            }
        );
        Ok(())
    }
}
