use std::{error::Error, fmt};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InvalidTurnFacts(pub f64);

impl fmt::Display for InvalidTurnFacts {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "invalid turn facts code {}", self.0)
    }
}

impl Error for InvalidTurnFacts {}

pub(super) fn bits_from_host(value: f64, max: u16) -> Result<u16, InvalidTurnFacts> {
    if !(0.0..=f64::from(max)).contains(&value) || value.fract() != 0.0 {
        return Err(InvalidTurnFacts(value));
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the validated argument is an integer in the u16 range"
    )]
    let flags = value as u16;
    Ok(flags)
}

/// Whether the reason, step budget, and cancellation state permit more work.
pub fn budget_reminders(thresholds: impl IntoIterator<Item = f64>, maximum: f64) -> Vec<f64> {
    let mut reminders = thresholds
        .into_iter()
        .filter(|value| *value > 0.0 && *value < maximum)
        .collect::<Vec<_>>();
    reminders.sort_by(|left, right| right.total_cmp(left));
    reminders
}

pub fn token_budget_exhausted(tokens: Option<f64>, maximum: Option<f64>) -> bool {
    tokens.zip(maximum).is_some_and(|(tokens, maximum)| tokens >= maximum)
}

pub fn turn_steps_available(reason_allows_work: bool, work_steps: f64, limit: f64, aborted: bool) -> bool {
    reason_allows_work && work_steps < limit && !aborted
}

/// Extensible SDK stop reasons other than these three follow the ordinary path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RoundFinish {
    Other,
    Aborted,
    Error,
    MaxTokens,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum RoundDecision {
    Aborted = 0,
    Error = 1,
    UsageRequired = 2,
    Retry = 3,
    MaxTokens = 4,
    UsageUnavailable = 5,
    Finalize = 6,
    Completed = 7,
    Dispatch = 8,
}

#[derive(Clone, Copy, Debug)]
pub struct RoundFacts {
    pub finish: RoundFinish,
    pub aborted: bool,
    pub usage_required: bool,
    pub has_usage_stop: bool,
    pub has_calls: bool,
    pub has_tools: bool,
    pub usage_unavailable: bool,
    pub dedicated_final: bool,
}

impl RoundFacts {
    pub fn decide(self) -> RoundDecision {
        use RoundDecision as Decision;

        if self.aborted || self.finish == RoundFinish::Aborted {
            return Decision::Aborted;
        }
        if self.finish == RoundFinish::Error && self.has_usage_stop {
            return Decision::Error;
        }
        if self.usage_required && (!self.has_calls || !self.has_tools) {
            return Decision::UsageRequired;
        }
        if !self.usage_required {
            match self.finish {
                RoundFinish::Error => return Decision::Retry,
                RoundFinish::MaxTokens => return Decision::MaxTokens,
                _ => {}
            }
        }
        if !self.has_calls && self.usage_unavailable {
            return Decision::UsageUnavailable;
        }
        if !self.has_calls && self.dedicated_final {
            return Decision::Finalize;
        }
        if self.has_calls && self.has_tools {
            Decision::Dispatch
        } else {
            Decision::Completed
        }
    }
}

/// Host encoding uses the two low bits for finish and bits 2–8 for facts
/// in declaration order. Only these flags cross the JS binding.
pub fn round_decision(flags: f64) -> Result<RoundDecision, InvalidTurnFacts> {
    let bits = bits_from_host(flags, 511)?;
    let finish = match bits & 3 {
        1 => RoundFinish::Aborted,
        2 => RoundFinish::Error,
        3 => RoundFinish::MaxTokens,
        _ => RoundFinish::Other,
    };
    Ok(RoundFacts {
        finish,
        aborted: bits & 4 != 0,
        usage_required: bits & 8 != 0,
        has_usage_stop: bits & 16 != 0,
        has_calls: bits & 32 != 0,
        has_tools: bits & 64 != 0,
        usage_unavailable: bits & 128 != 0,
        dedicated_final: bits & 256 != 0,
    }
    .decide())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum ToolRoundStop {
    None = 0,
    Concluded = 1,
    Aborted = 2,
    UsageRequired = 3,
    UsageUnavailable = 4,
}

#[derive(Clone, Copy, Debug)]
pub struct ToolRoundFacts {
    pub concluded: bool,
    pub aborted: bool,
    pub usage_required: bool,
    pub usage_unavailable: bool,
}

impl ToolRoundFacts {
    pub fn decide(self) -> ToolRoundStop {
        if self.concluded {
            ToolRoundStop::Concluded
        } else if self.aborted {
            ToolRoundStop::Aborted
        } else if self.usage_required {
            ToolRoundStop::UsageRequired
        } else if self.usage_unavailable {
            ToolRoundStop::UsageUnavailable
        } else {
            ToolRoundStop::None
        }
    }
}

pub fn tool_round_stop(flags: f64) -> Result<ToolRoundStop, InvalidTurnFacts> {
    let bits = bits_from_host(flags, 15)?;
    Ok(ToolRoundFacts {
        concluded: bits & 1 != 0,
        aborted: bits & 2 != 0,
        usage_required: bits & 4 != 0,
        usage_unavailable: bits & 8 != 0,
    }
    .decide())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum TurnExhaustion {
    None = 0,
    Tokens = 1,
    ToolCycle = 2,
    ToolCalls = 3,
    ConsecutiveToolErrors = 4,
    RepeatedToolCall = 5,
    Steps = 6,
}

#[derive(Clone, Copy, Debug)]
pub struct ExhaustionFacts {
    pub token_limit: bool,
    pub report_reserve_reached: bool,
    pub tool_cycle_limit: bool,
    pub tool_call_limit: bool,
    pub tool_error_limit: bool,
    pub tool_repeat_limit: bool,
    pub step_limit: bool,
    pub finalizing: bool,
    pub recovered_only_replan: bool,
}

impl ExhaustionFacts {
    pub fn decide(self) -> TurnExhaustion {
        use TurnExhaustion as Exhaustion;

        if self.finalizing {
            return if self.token_limit {
                Exhaustion::Tokens
            } else {
                Exhaustion::None
            };
        }
        if self.recovered_only_replan {
            return Exhaustion::None;
        }
        if self.token_limit || self.report_reserve_reached {
            Exhaustion::Tokens
        } else if self.tool_cycle_limit {
            Exhaustion::ToolCycle
        } else if self.tool_call_limit {
            Exhaustion::ToolCalls
        } else if self.tool_error_limit {
            Exhaustion::ConsecutiveToolErrors
        } else if self.tool_repeat_limit {
            Exhaustion::RepeatedToolCall
        } else if self.step_limit {
            Exhaustion::Steps
        } else {
            Exhaustion::None
        }
    }
}

pub fn turn_exhaustion(flags: f64) -> Result<TurnExhaustion, InvalidTurnFacts> {
    let bits = bits_from_host(flags, 511)?;
    Ok(ExhaustionFacts {
        token_limit: bits & 1 != 0,
        report_reserve_reached: bits & 2 != 0,
        tool_cycle_limit: bits & 4 != 0,
        tool_call_limit: bits & 8 != 0,
        tool_error_limit: bits & 16 != 0,
        tool_repeat_limit: bits & 32 != 0,
        step_limit: bits & 64 != 0,
        finalizing: bits & 128 != 0,
        recovered_only_replan: bits & 256 != 0,
    }
    .decide())
}

#[cfg(test)]
mod tests {
    use super::{
        RoundDecision, ToolRoundStop, TurnExhaustion, round_decision, tool_round_stop, turn_exhaustion,
        turn_steps_available,
    };

    #[test]
    fn round_decisions_preserve_abort_and_usage_precedence() {
        assert_eq!(round_decision(120.0), Ok(RoundDecision::Dispatch));
        assert_eq!(round_decision(24.0), Ok(RoundDecision::UsageRequired));
        assert_eq!(round_decision(18.0), Ok(RoundDecision::Error));
        assert_eq!(round_decision(22.0), Ok(RoundDecision::Aborted));
        assert_eq!(round_decision(2.0), Ok(RoundDecision::Retry));
        assert_eq!(round_decision(131.0), Ok(RoundDecision::MaxTokens));
        assert_eq!(round_decision(384.0), Ok(RoundDecision::UsageUnavailable));
        assert_eq!(round_decision(256.0), Ok(RoundDecision::Finalize));
    }

    #[test]
    fn tool_round_conclusion_takes_precedence_over_abort_and_usage() {
        assert_eq!(tool_round_stop(15.0), Ok(ToolRoundStop::Concluded));
        assert_eq!(tool_round_stop(14.0), Ok(ToolRoundStop::Aborted));
        assert_eq!(tool_round_stop(12.0), Ok(ToolRoundStop::UsageRequired));
        assert_eq!(tool_round_stop(8.0), Ok(ToolRoundStop::UsageUnavailable));
    }

    #[test]
    fn finalize_window_keeps_only_hard_token_limit() {
        assert_eq!(turn_exhaustion(127.0), Ok(TurnExhaustion::Tokens));
        assert_eq!(turn_exhaustion(255.0), Ok(TurnExhaustion::Tokens));
        assert_eq!(turn_exhaustion(254.0), Ok(TurnExhaustion::None));
        assert_eq!(turn_exhaustion(320.0), Ok(TurnExhaustion::None));
        assert_eq!(turn_exhaustion(112.0), Ok(TurnExhaustion::ConsecutiveToolErrors));
        assert_eq!(turn_exhaustion(64.0), Ok(TurnExhaustion::Steps));
    }

    #[test]
    fn invalid_bits_and_step_bounds() {
        for value in [f64::NAN, f64::INFINITY, -1.0, 0.5, 512.0] {
            assert!(round_decision(value).is_err());
            assert!(turn_exhaustion(value).is_err());
            assert!(tool_round_stop(value).is_err());
        }
        assert!(turn_steps_available(true, 10.0, f64::INFINITY, false));
        assert!(!turn_steps_available(false, 0.0, 5.0, false));
        assert!(!turn_steps_available(true, 5.0, 5.0, false));
        assert!(!turn_steps_available(true, 4.0, 5.0, true));
    }
}
