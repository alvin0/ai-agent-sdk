use std::{error::Error, fmt};

pub mod finalization;
pub mod policy;
pub mod reminders;
pub mod retry;

/// An operation for the host to perform. Data owned by the host, including
/// messages, callback errors, and streams, does not cross this interface.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum TurnAction {
    RequestWorkRound = 1,
    DispatchTools = 2,
    OpenFinalizeWindow = 3,
    BeforeCompletion = 4,
    EnsureTerminalAnswer = 5,
    AfterTurn = 6,
    RecheckTerminalAnswer = 7,
    Finish = 8,
    Yield = 9,
}

/// A host operation's result. Which results are valid depends on the action.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum TurnFeedback {
    Start = 0,
    Continue = 1,
    Stop = 2,
    Dispatch = 3,
    Yield = 4,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InvalidTurnFeedback(pub f64);

impl fmt::Display for InvalidTurnFeedback {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "invalid turn feedback code {}", self.0)
    }
}

impl Error for InvalidTurnFeedback {}

impl TryFrom<f64> for TurnFeedback {
    type Error = InvalidTurnFeedback;

    fn try_from(value: f64) -> Result<Self, Self::Error> {
        match value {
            0.0 => Ok(Self::Start),
            1.0 => Ok(Self::Continue),
            2.0 => Ok(Self::Stop),
            3.0 => Ok(Self::Dispatch),
            4.0 => Ok(Self::Yield),
            _ => Err(InvalidTurnFeedback(value)),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TurnTransitionError {
    pub previous_action: Option<TurnAction>,
    pub feedback: TurnFeedback,
}

impl fmt::Display for TurnTransitionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "turn feedback {:?} cannot follow {:?}",
            self.feedback, self.previous_action
        )
    }
}

impl Error for TurnTransitionError {}

/// Drives one bounded turn. Hosts await each operation and return its feedback
/// before starting the next operation, preserving event backpressure.
#[derive(Debug, Default)]
pub struct TurnDriver {
    action: Option<TurnAction>,
}

impl TurnDriver {
    pub fn advance(&mut self, feedback: TurnFeedback) -> Result<TurnAction, TurnTransitionError> {
        let action = next_action(self.action, feedback).ok_or(TurnTransitionError {
            previous_action: self.action,
            feedback,
        })?;
        self.action = Some(action);
        Ok(action)
    }
}

fn next_action(previous: Option<TurnAction>, feedback: TurnFeedback) -> Option<TurnAction> {
    use TurnAction as Action;
    use TurnFeedback as Feedback;

    match (previous, feedback) {
        (None, Feedback::Start)
        | (
            Some(
                Action::RequestWorkRound
                | Action::DispatchTools
                | Action::OpenFinalizeWindow
                | Action::BeforeCompletion
                | Action::AfterTurn,
            ),
            Feedback::Continue,
        ) => Some(Action::RequestWorkRound),
        (Some(Action::RequestWorkRound), Feedback::Dispatch) => Some(Action::DispatchTools),
        (Some(Action::RequestWorkRound | Action::DispatchTools), Feedback::Stop) => Some(Action::OpenFinalizeWindow),
        (Some(Action::OpenFinalizeWindow), Feedback::Stop) => Some(Action::BeforeCompletion),
        (Some(Action::BeforeCompletion | Action::AfterTurn), Feedback::Yield) => Some(Action::Yield),
        (Some(Action::BeforeCompletion), Feedback::Stop) => Some(Action::EnsureTerminalAnswer),
        (Some(Action::EnsureTerminalAnswer), Feedback::Continue) => Some(Action::AfterTurn),
        (Some(Action::AfterTurn), Feedback::Stop) => Some(Action::RecheckTerminalAnswer),
        (Some(Action::RecheckTerminalAnswer), Feedback::Stop) => Some(Action::Finish),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{TurnAction as Action, TurnDriver, TurnFeedback as Feedback, TurnTransitionError};

    fn assert_turn(steps: &[(Feedback, Action)]) {
        let mut driver = TurnDriver::default();
        for &(feedback, action) in steps {
            assert_eq!(driver.advance(feedback), Ok(action));
        }
        assert_eq!(
            driver.advance(Feedback::Start),
            Err(TurnTransitionError {
                previous_action: steps.last().map(|&(_, action)| action),
                feedback: Feedback::Start,
            })
        );
    }

    #[test]
    fn retries_runs_tools_and_finishes() {
        assert_turn(&[
            (Feedback::Start, Action::RequestWorkRound),
            (Feedback::Continue, Action::RequestWorkRound),
            (Feedback::Dispatch, Action::DispatchTools),
            (Feedback::Continue, Action::RequestWorkRound),
            (Feedback::Dispatch, Action::DispatchTools),
            (Feedback::Stop, Action::OpenFinalizeWindow),
            (Feedback::Stop, Action::BeforeCompletion),
            (Feedback::Stop, Action::EnsureTerminalAnswer),
            (Feedback::Continue, Action::AfterTurn),
            (Feedback::Stop, Action::RecheckTerminalAnswer),
            (Feedback::Stop, Action::Finish),
        ]);
    }

    #[test]
    fn finalizes_continues_and_yields_before_completion() {
        assert_turn(&[
            (Feedback::Start, Action::RequestWorkRound),
            (Feedback::Stop, Action::OpenFinalizeWindow),
            (Feedback::Continue, Action::RequestWorkRound),
            (Feedback::Stop, Action::OpenFinalizeWindow),
            (Feedback::Stop, Action::BeforeCompletion),
            (Feedback::Continue, Action::RequestWorkRound),
            (Feedback::Stop, Action::OpenFinalizeWindow),
            (Feedback::Stop, Action::BeforeCompletion),
            (Feedback::Yield, Action::Yield),
        ]);
    }

    #[test]
    fn end_hook_can_continue_or_yield() {
        assert_turn(&[
            (Feedback::Start, Action::RequestWorkRound),
            (Feedback::Stop, Action::OpenFinalizeWindow),
            (Feedback::Stop, Action::BeforeCompletion),
            (Feedback::Stop, Action::EnsureTerminalAnswer),
            (Feedback::Continue, Action::AfterTurn),
            (Feedback::Continue, Action::RequestWorkRound),
            (Feedback::Stop, Action::OpenFinalizeWindow),
            (Feedback::Stop, Action::BeforeCompletion),
            (Feedback::Stop, Action::EnsureTerminalAnswer),
            (Feedback::Continue, Action::AfterTurn),
            (Feedback::Yield, Action::Yield),
        ]);
    }

    #[test]
    fn rejected_feedback_preserves_phase() {
        let mut driver = TurnDriver::default();
        assert!(driver.advance(Feedback::Dispatch).is_err());
        assert_eq!(driver.advance(Feedback::Start), Ok(Action::RequestWorkRound));
        assert!(driver.advance(Feedback::Yield).is_err());
        assert_eq!(driver.advance(Feedback::Dispatch), Ok(Action::DispatchTools));
    }
}
