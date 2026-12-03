//! Finalization decisions. Host callbacks and history reads stay staged
//! so ineligible turns never evaluate their deferred facts.

use super::policy::{InvalidTurnFacts, bits_from_host};
use std::{error::Error, fmt};

/// Only a completed turn at its step limit or a forced budget answer can
/// open a confirmation window.
pub fn finalize_window_reason(kind: u8, forced: bool, work_step: f64, max_steps: f64) -> bool {
    match kind {
        1 => work_step >= max_steps,
        2 => forced,
        _ => false,
    }
}

pub fn finalize_window_fits(spent: f64, reserve: f64, max_tokens: f64) -> bool {
    spent + reserve <= max_tokens
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum FinalizedAnswerAction {
    Restore = 0,
    Ask = 1,
    Keep = 2,
}

/// Bits carry completion, visible text, known confirmation and approval.
pub fn finalized_answer_action(flags: f64) -> Result<FinalizedAnswerAction, InvalidTurnFacts> {
    let bits = bits_from_host(flags, 15)?;
    let completed_with_text = bits & 3 == 3;
    let confirmation_known = bits & 4 != 0;
    let confirmed = bits & 8 != 0;

    Ok(if !completed_with_text {
        FinalizedAnswerAction::Restore
    } else if !confirmation_known {
        FinalizedAnswerAction::Ask
    } else if confirmed {
        FinalizedAnswerAction::Keep
    } else {
        FinalizedAnswerAction::Restore
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum TerminalAnswerAction {
    Skip = 0,
    Answered = 1,
    Deliver = 2,
    CheckAdmission = 3,
    UseUnansweredReason = 4,
    UseEmptyReason = 5,
    UseStepLimit = 6,
    UseUnansweredFailure = 7,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TerminalActionError {
    InvalidPhase(u8),
    InvalidFacts(InvalidTurnFacts),
}

impl fmt::Display for TerminalActionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPhase(phase) => write!(formatter, "invalid terminal answer phase {phase}"),
            Self::InvalidFacts(error) => error.fmt(formatter),
        }
    }
}

impl Error for TerminalActionError {}

fn answer_present(bits: u16) -> TerminalAnswerAction {
    let visible_answer = bits & 8 != 0;
    let reason_has_answer = matches!(bits & 7, 1..=3);
    if visible_answer && reason_has_answer {
        TerminalAnswerAction::Answered
    } else {
        TerminalAnswerAction::Skip
    }
}

fn recovery_action(bits: u16, work_steps: f64, max_steps: f64) -> TerminalAnswerAction {
    let completed = bits & 1 != 0;
    let answered = bits & 2 != 0;
    let unanswered_input = bits & 4 != 0;
    let blocked = bits & 8 != 0;
    let admission_known = bits & 16 != 0;

    if !answered {
        return TerminalAnswerAction::Deliver;
    }
    if !unanswered_input {
        return TerminalAnswerAction::Skip;
    }
    if !completed || work_steps >= max_steps {
        TerminalAnswerAction::Deliver
    } else if !admission_known {
        TerminalAnswerAction::CheckAdmission
    } else if blocked {
        TerminalAnswerAction::Deliver
    } else {
        TerminalAnswerAction::Skip
    }
}

fn delivered_reason(bits: u16) -> TerminalAnswerAction {
    if bits & 2 != 0 {
        TerminalAnswerAction::UseUnansweredReason
    } else if bits & 1 != 0 {
        TerminalAnswerAction::UseEmptyReason
    } else {
        TerminalAnswerAction::Skip
    }
}

/// Return the next terminal-answer operation. The host checks admission only
/// when requested and retains its real reason and history objects.
pub fn terminal_answer_action(
    phase: u8,
    flags: f64,
    work_steps: f64,
    max_steps: f64,
) -> Result<TerminalAnswerAction, TerminalActionError> {
    let limit = match phase {
        0 => 15,
        1 => 31,
        2 => 3,
        3 => 0,
        _ => return Err(TerminalActionError::InvalidPhase(phase)),
    };
    let bits = bits_from_host(flags, limit).map_err(TerminalActionError::InvalidFacts)?;
    Ok(match phase {
        0 => answer_present(bits),
        1 => recovery_action(bits, work_steps, max_steps),
        2 => delivered_reason(bits),
        3 if work_steps >= max_steps => TerminalAnswerAction::UseStepLimit,
        3 => TerminalAnswerAction::UseUnansweredFailure,
        _ => return Err(TerminalActionError::InvalidPhase(phase)),
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum FinalRoundDisposition {
    Completed = 0,
    Aborted = 1,
    Error = 2,
    InvalidToolCall = 3,
    MaxTokens = 4,
    UsageRequired = 5,
    UsageUnavailable = 6,
}

/// Select the terminal disposition before the host materializes its original
/// failure, budget or accounting object. Flags are abort, error, invalid tool
/// call on a forced answer, output limit, and the two usage gates.
pub fn final_round_disposition(flags: f64) -> Result<FinalRoundDisposition, InvalidTurnFacts> {
    use FinalRoundDisposition as Disposition;

    let facts = bits_from_host(flags, 63)?;
    Ok(if facts & 1 != 0 {
        Disposition::Aborted
    } else if facts & 2 != 0 {
        if facts & 4 != 0 {
            Disposition::InvalidToolCall
        } else {
            Disposition::Error
        }
    } else if facts & 8 != 0 {
        Disposition::MaxTokens
    } else if facts & 16 != 0 {
        Disposition::UsageRequired
    } else if facts & 32 != 0 {
        Disposition::UsageUnavailable
    } else {
        Disposition::Completed
    })
}

#[cfg(test)]
mod tests {
    use super::{
        FinalRoundDisposition, FinalizedAnswerAction, TerminalActionError, TerminalAnswerAction,
        final_round_disposition, finalize_window_fits, finalize_window_reason, finalized_answer_action,
        terminal_answer_action,
    };

    #[test]
    fn final_rounds_keep_failure_output_limit_and_usage_precedence() {
        use FinalRoundDisposition as Disposition;

        assert_eq!(final_round_disposition(63.0), Ok(Disposition::Aborted));
        assert_eq!(final_round_disposition(58.0), Ok(Disposition::Error));
        assert_eq!(final_round_disposition(62.0), Ok(Disposition::InvalidToolCall));
        assert_eq!(final_round_disposition(56.0), Ok(Disposition::MaxTokens));
        assert_eq!(final_round_disposition(48.0), Ok(Disposition::UsageRequired));
        assert_eq!(final_round_disposition(32.0), Ok(Disposition::UsageUnavailable));
        assert_eq!(final_round_disposition(0.0), Ok(Disposition::Completed));
        assert!(final_round_disposition(f64::NAN).is_err());
    }

    #[test]
    fn window_requires_finalizable_reason_and_full_reserve() {
        assert!(!finalize_window_reason(1, false, 2.0, 3.0));
        assert!(finalize_window_reason(1, false, 3.0, 3.0));
        assert!(finalize_window_reason(2, true, 0.0, 3.0));
        assert!(!finalize_window_reason(2, false, 3.0, 3.0));
        assert!(finalize_window_fits(10.0, 3.0, 13.0));
        assert!(!finalize_window_fits(10.0, 3.0, 12.0));
    }

    #[test]
    fn asks_for_confirmation_only_for_a_completed_answer() {
        assert_eq!(finalized_answer_action(0.0), Ok(FinalizedAnswerAction::Restore));
        assert_eq!(finalized_answer_action(3.0), Ok(FinalizedAnswerAction::Ask));
        assert_eq!(finalized_answer_action(7.0), Ok(FinalizedAnswerAction::Restore));
        assert_eq!(finalized_answer_action(15.0), Ok(FinalizedAnswerAction::Keep));
    }

    #[test]
    fn detects_existing_answers_by_visible_content_and_reason() {
        let action = |flags| terminal_answer_action(0, flags, 0.0, 0.0);
        assert_eq!(action(1.0), Ok(TerminalAnswerAction::Skip));
        assert_eq!(action(8.0), Ok(TerminalAnswerAction::Skip));
        for kind in [9.0, 10.0, 11.0] {
            assert_eq!(action(kind), Ok(TerminalAnswerAction::Answered));
        }
    }

    #[test]
    fn asks_admission_only_for_answered_turns_with_unanswered_input_and_room() {
        let action = |flags| terminal_answer_action(1, flags, 0.0, 2.0);
        assert_eq!(action(0.0), Ok(TerminalAnswerAction::Deliver));
        assert_eq!(action(3.0), Ok(TerminalAnswerAction::Skip));
        assert_eq!(action(7.0), Ok(TerminalAnswerAction::CheckAdmission));
        assert_eq!(action(31.0), Ok(TerminalAnswerAction::Deliver));
        assert_eq!(action(23.0), Ok(TerminalAnswerAction::Skip));
        assert_eq!(
            terminal_answer_action(1, 7.0, 2.0, 2.0),
            Ok(TerminalAnswerAction::Deliver)
        );
    }

    #[test]
    fn post_delivery_reason_preserves_terminal_errors() {
        let action = |flags| terminal_answer_action(2, flags, 0.0, 0.0);
        assert_eq!(action(0.0), Ok(TerminalAnswerAction::Skip));
        assert_eq!(action(1.0), Ok(TerminalAnswerAction::UseEmptyReason));
        assert_eq!(action(3.0), Ok(TerminalAnswerAction::UseUnansweredReason));
        assert_eq!(
            terminal_answer_action(3, 0.0, 2.0, 2.0),
            Ok(TerminalAnswerAction::UseStepLimit)
        );
        assert_eq!(
            terminal_answer_action(3, 0.0, 0.0, 2.0),
            Ok(TerminalAnswerAction::UseUnansweredFailure)
        );
        assert_eq!(
            terminal_answer_action(4, 0.0, 0.0, 0.0),
            Err(TerminalActionError::InvalidPhase(4))
        );
    }
}
