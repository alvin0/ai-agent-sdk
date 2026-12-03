//! Async entry point for Rust applications that supply their own providers and tools.

use crate::execution::{TurnAction, TurnDriver, TurnFeedback, TurnTransitionError};
use std::{error::Error, fmt};

/// How control returned to the application.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TurnExit {
    Finished,
    Yielded,
}

/// A host operation failed or its feedback did not match the requested action.
#[derive(Debug)]
pub enum RunError<E> {
    Host(E),
    Transition(TurnTransitionError),
}

impl<E: fmt::Display> fmt::Display for RunError<E> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Host(error) => error.fmt(formatter),
            Self::Transition(error) => error.fmt(formatter),
        }
    }
}

impl<E: Error + 'static> Error for RunError<E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Host(error) => Some(error),
            Self::Transition(error) => Some(error),
        }
    }
}

/// Drives a turn using the lifecycle shared by the JavaScript bindings.
///
/// Each action gets exclusive access to the captured host state until its
/// future resolves. Dropping this future drops the in-flight host future.
/// Applications that spawn detached work in a callback own its cancellation.
pub async fn run_turn<E>(
    mut perform: impl AsyncFnMut(TurnAction) -> Result<TurnFeedback, E>,
) -> Result<TurnExit, RunError<E>> {
    let mut driver = TurnDriver::default();
    let mut feedback = TurnFeedback::Start;
    loop {
        match driver.advance(feedback).map_err(RunError::Transition)? {
            TurnAction::Finish => return Ok(TurnExit::Finished),
            TurnAction::Yield => return Ok(TurnExit::Yielded),
            operation => feedback = perform(operation).await.map_err(RunError::Host)?,
        }
    }
}
