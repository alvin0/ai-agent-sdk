//! Admit one real timer or model read receipt from the host.
use super::model_timers::{Cause, Fault as TimerFault, Limits, ModelTimers, Wait};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReadReceipt {
    call_started_at: f64,
    opened_at: f64,
    last_read_at: Option<f64>,
    wake_at: Option<f64>,
}

impl ReadReceipt {
    pub(in crate::run_engine) fn wake(call_started_at: f64, opened_at: f64, now: f64) -> Self {
        Self {
            call_started_at,
            opened_at,
            last_read_at: None,
            wake_at: Some(now),
        }
    }

    pub(in crate::run_engine) fn completed(call_started_at: f64, opened_at: f64, now: f64) -> Self {
        Self {
            call_started_at,
            opened_at,
            last_read_at: Some(now),
            wake_at: None,
        }
    }
}

pub(super) enum NextRead {
    Wait { delay_ms: f64 },
    TimeLimit { cause: Cause, limit_ms: u32 },
}

pub(super) struct ReadGate {
    limits: Limits,
    timers: Option<ModelTimers>,
    last_sample: Option<f64>,
    waiting_since: Option<f64>,
}

impl ReadGate {
    pub(super) const fn new(limits: Limits) -> Self {
        Self {
            limits,
            timers: None,
            last_sample: None,
            waiting_since: None,
        }
    }

    pub(super) fn receive(&mut self, sample: ReadReceipt) -> Result<NextRead, TimerFault> {
        let anchor = sample.last_read_at.or(self.waiting_since).unwrap_or(sample.opened_at);
        let observed_at = sample.wake_at.unwrap_or(anchor);
        if !anchor.is_finite()
            || !observed_at.is_finite()
            || !sample.opened_at.is_finite()
            || self.last_sample.is_some_and(|last| sample.opened_at < last)
            || sample.opened_at < sample.call_started_at
            || sample.last_read_at.is_some_and(|read| read < sample.opened_at)
            || observed_at < anchor
        {
            return Err(TimerFault::InvalidSample);
        }
        let timers = match &mut self.timers {
            Some(timers) if timers.started_at() == sample.call_started_at => timers,
            Some(_) => return Err(TimerFault::InvalidSample),
            slot => slot.insert(ModelTimers::new(self.limits, sample.call_started_at)?),
        };
        self.last_sample = Some(observed_at);
        self.waiting_since = sample.wake_at.map(|_| anchor);
        if sample.wake_at.is_none() {
            return Ok(NextRead::Wait {
                delay_ms: timers.next_delay(observed_at)?,
            });
        }
        let id = timers.register_wait(anchor)?;
        match timers.woke(id, observed_at)? {
            Wait::Arm { delay_ms, .. } => Ok(NextRead::Wait { delay_ms }),
            Wait::TimedOut { cause, limit_ms } => Ok(NextRead::TimeLimit { cause, limit_ms }),
            Wait::Stale => Err(TimerFault::InvalidSample),
        }
    }
}

impl super::Round {
    pub(in crate::run_engine) fn read_start_delay(&self) -> Option<f64> {
        self.reads.as_ref().map(|read| read.limits.first_delay())
    }

    pub(super) fn accept_read_wait(
        &mut self,
        wait: Option<ReadReceipt>,
        step: &mut crate::run_engine::Step,
    ) -> Result<(), crate::run_engine::Fault> {
        use crate::run_engine::{Fault, ModelFailure};
        let (read, wait) = match (&mut self.reads, wait) {
            (Some(read), Some(wait)) => (read, wait),
            (None, None) => return Ok(()),
            _ => return Err(Fault::CompletionKind),
        };
        match read.receive(wait).map_err(|fault| match fault {
            TimerFault::InvalidLimit => Fault::InvalidConfig,
            TimerFault::InvalidSample => Fault::CompletionKind,
            TimerFault::Exhausted => Fault::IdExhausted,
        })? {
            NextRead::Wait { delay_ms } => step.model_wait_ms = Some(delay_ms),
            NextRead::TimeLimit { cause, limit_ms } => {
                let message = match cause {
                    Cause::Total => format!("model stream exceeded {limit_ms}ms"),
                    Cause::Idle => format!("model stream sent no data for {limit_ms}ms"),
                };
                self.admission
                    .reject_timeout(ModelFailure::local("MODEL_TIMEOUT", message));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Cause, Limits, NextRead, ReadGate, ReadReceipt, TimerFault as Fault};

    #[test]
    fn a_timer_armed_before_a_chunk_rearms_from_the_actual_read() -> Result<(), Fault> {
        let limits: Limits = serde_json::from_str(r#"{"idleMs":3,"totalMs":8}"#).map_err(|_| Fault::InvalidLimit)?;
        let mut gate = ReadGate::new(limits);
        let early = gate.receive(ReadReceipt {
            call_started_at: 10.0,
            opened_at: 10.0,
            last_read_at: Some(12.5),
            wake_at: Some(13.0),
        })?;
        assert!(matches!(early, NextRead::Wait { delay_ms: 3.0 }));
        let due = gate.receive(ReadReceipt {
            call_started_at: 10.0,
            opened_at: 13.5,
            last_read_at: None,
            wake_at: Some(15.5),
        })?;
        assert!(matches!(
            due,
            NextRead::TimeLimit {
                cause: Cause::Idle,
                limit_ms: 3
            }
        ));
        Ok(())
    }
}
