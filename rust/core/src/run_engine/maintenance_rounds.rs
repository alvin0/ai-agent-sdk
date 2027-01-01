//! Pressure and provider-overflow admission over a session's compaction state.
use crate::{memory::CompactionState, run_engine::CompactionTrigger as Trigger};
use serde::Deserialize;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Config {
    pub(super) auto: bool,
    pub(super) pressure_retries: u64,
    pub(super) overflow_retries: u64,
}

#[derive(Clone, Copy)]
pub(super) struct Checkpoint {
    pub(super) after: f64,
    pub(super) threshold: Option<f64>,
    pub(super) backoff_steps: Option<u32>,
}

pub(super) enum Receipt {
    Skipped,
    Failed,
    Committed(Checkpoint),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
/// Next action for the foreground compaction driver.
pub enum Next {
    /// Resume ordinary work.
    Dispatch,
    /// Attempt another checkpoint with this trigger.
    Compact(Trigger),
    /// Retry the request that overflowed its context window.
    RetryRequest,
}

enum Pending {
    Pressure { retries: u64, last: Option<Checkpoint> },
    Overflow,
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct PressureKey {
    system: Option<String>,
    limit: Option<f64>,
}

#[derive(Default)]
pub(super) struct Window {
    key: Option<PressureKey>,
    margin: Option<f64>,
}

impl Window {
    pub(super) fn start(&mut self, key: Option<PressureKey>) {
        if self.key != key {
            self.margin = None;
        }
        self.key = key;
    }

    pub(super) fn remember(&mut self, margin: Option<f64>) {
        self.margin = self.key.as_ref().and(margin);
    }

    pub(super) fn below(&self, history: &super::Messages) -> bool {
        let Some(mut remaining) = self.margin else { return false };
        // A UTF-8 byte bounds a UTF-16 unit. Each text block rounds up
        // independently. Keep other block kinds on the exact estimator.
        for message in history.projected() {
            remaining -= 4.;
            for block in &message.content {
                let cost = text_cost(&block.kind, block.fields.get("text"));
                remaining -= cost.unwrap_or(f64::INFINITY);
            }
            if remaining <= 0. {
                return false;
            }
        }
        remaining > 0.
    }
}

fn text_cost(kind: &str, value: Option<&serde_json::Value>) -> Option<f64> {
    if kind != "text" {
        return None;
    }
    let bytes = u32::try_from(value?.as_str()?.len()).ok()?;
    Some(f64::from(bytes.div_ceil(4)) + 2.)
}

pub(super) struct Maintenance {
    config: Config,
    state: CompactionState,
    pending: Option<Pending>,
    pub(super) budget_known: bool,
    pub(super) pressure_window: Window,
}

impl Maintenance {
    pub(super) fn new(config: Config) -> Self {
        Self {
            config,
            state: CompactionState::default(),
            pending: None,
            budget_known: false,
            pressure_window: Window::default(),
        }
    }

    pub(super) const fn is_auto(&self) -> bool {
        self.config.auto
    }

    /// Begin pressure maintenance before the first model checkpoint of a work step.
    pub(super) fn pressure(&mut self, turn: u32) -> Next {
        if self.pending.is_some() || !self.config.auto || self.state.consume_pressure_cooldown() {
            return Next::Dispatch;
        }
        self.select_turn(turn);
        self.state.begin_pressure();
        self.pending = Some(Pending::Pressure {
            retries: self.config.pressure_retries,
            last: None,
        });
        Next::Compact(Trigger::Pressure)
    }

    /// Retry only a provider failure already classified as context overflow.
    pub(super) fn overflow(&mut self, turn: u32) -> Next {
        if self.pending.is_some() || self.config.overflow_retries == 0 {
            return Next::Dispatch;
        }
        self.select_turn(turn);
        if !self
            .state
            .allow_overflow(crate::run_engine::option_number(self.config.overflow_retries))
        {
            return Next::Dispatch;
        }
        self.pending = Some(Pending::Overflow);
        Next::Compact(Trigger::ContextOverflow)
    }

    fn select_turn(&mut self, turn: u32) {
        let turn = f64::from(turn);
        if !self.state.is_overflow_turn(turn) {
            self.state.reset_overflow_turn(turn);
        }
    }

    pub(super) fn complete(&mut self, receipt: Receipt) -> Option<Next> {
        self.budget_known |= !matches!(receipt, Receipt::Failed);
        match self.pending.take()? {
            Pending::Overflow => Some(self.complete_overflow(receipt)),
            Pending::Pressure { retries, last } => Some(self.complete_pressure(retries, last, receipt)),
        }
    }

    pub(super) fn cancel(&mut self) {
        self.pending = None;
    }

    fn complete_overflow(&mut self, receipt: Receipt) -> Next {
        if matches!(receipt, Receipt::Committed(_)) {
            self.state.complete_overflow();
            Next::RetryRequest
        } else {
            Next::Dispatch
        }
    }

    fn complete_pressure(&mut self, retries: u64, mut last: Option<Checkpoint>, receipt: Receipt) -> Next {
        match receipt {
            Receipt::Skipped => (),
            Receipt::Failed => {
                self.state.fail_pressure();
                return Next::Dispatch;
            }
            Receipt::Committed(checkpoint) => {
                if let Some(steps) = checkpoint.backoff_steps {
                    self.state.set_pressure_backoff(f64::from(steps));
                } else if retries > 0 {
                    self.pending = Some(Pending::Pressure {
                        retries: retries - 1,
                        last: Some(checkpoint),
                    });
                    return Next::Compact(Trigger::Pressure);
                }
                last = Some(checkpoint);
            }
        }
        if let Some(Checkpoint {
            after,
            threshold: Some(threshold),
            ..
        }) = last
        {
            self.state.finish_pressure(after, threshold);
        }
        Next::Dispatch
    }
}

#[cfg(test)]
mod tests {
    use super::{Checkpoint, Config, Maintenance, Next, Receipt, Trigger};

    #[test]
    fn keeps_retry_bounds_and_applies_pressure_cooldown_after_the_last_checkpoint() {
        let mut state = Maintenance::new(Config {
            auto: true,
            pressure_retries: 1,
            overflow_retries: 0,
        });
        let pressure = Next::Compact(Trigger::Pressure);
        assert_eq!(state.pressure(1), pressure);
        let committed = || {
            Receipt::Committed(Checkpoint {
                after: 40.0,
                threshold: Some(30.0),
                backoff_steps: None,
            })
        };
        assert_eq!(state.complete(committed()), Some(pressure));
        assert_eq!(state.complete(committed()), Some(Next::Dispatch));
        for _ in 0..4 {
            assert_eq!(state.pressure(1), Next::Dispatch);
        }
        assert_eq!(state.pressure(1), pressure);
        state.cancel();
        assert_eq!(state.complete(Receipt::Skipped), None);
        assert_eq!(state.overflow(1), Next::Dispatch);
    }

    #[test]
    fn shares_overflow_recovery_limits_with_pressure_and_resets_them_on_new_turns() {
        let mut state = Maintenance::new(Config {
            auto: true,
            pressure_retries: 0,
            overflow_retries: 1,
        });
        let overflow = Next::Compact(Trigger::ContextOverflow);
        assert_eq!(state.overflow(1), overflow);
        assert_eq!(state.complete(Receipt::Failed), Some(Next::Dispatch));
        assert_eq!(state.overflow(1), overflow);
        assert_eq!(
            state.complete(Receipt::Committed(Checkpoint {
                after: 9.0,
                threshold: None,
                backoff_steps: None,
            })),
            Some(Next::RetryRequest)
        );
        assert_eq!(state.pressure(1), Next::Compact(Trigger::Pressure));
        assert_eq!(state.complete(Receipt::Skipped), Some(Next::Dispatch));
        assert_eq!(state.overflow(1), Next::Dispatch);
        assert_eq!(state.overflow(2), overflow);
    }
}
