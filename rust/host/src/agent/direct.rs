//! One run over a caller's owned journal, using the ordinary effect driver.
use super::{Session, SessionBuilder};
use crate::{Error, History, Response, Run, UserInput, core::run_engine::agent::DirectEntry};

/// A single direct invocation. The journal is moved into the run without copying messages.
/// Use [Self::stream] to observe events and [Self::into_history] to recover the journal after interruption.
pub struct DirectRun {
    session: Session,
    entry: DirectEntry,
}

/// Prepare an agent invocation from history without appending a prompt.
/// Agent events enclose the turn events. The model defaults and tools come from the builder.
pub fn run_agent(session: SessionBuilder, history: History) -> Result<DirectRun, Error> {
    DirectRun::open(session, history, DirectEntry::Agent)
}

/// Prepare a plain turn from history. The model's text is literal and there are no agent wrapper events.
pub fn run_turn(session: SessionBuilder, history: History) -> Result<DirectRun, Error> {
    DirectRun::open(session, history, DirectEntry::Turn)
}

impl DirectRun {
    fn open(mut builder: SessionBuilder, history: History, entry: DirectEntry) -> Result<Self, Error> {
        builder.handlers.lifecycle.for_direct(entry);
        builder.options.for_direct(&builder.agent.definition);
        Ok(Self {
            session: builder.open_with_history(history)?,
            entry,
        })
    }

    /// Start reading from the current journal. Dropping this reader interrupts pending work.
    pub fn stream(&mut self) -> Run<'_> {
        self.session.stream(UserInput::History(self.entry))
    }

    /// Finish without consuming events. Return the committed journal even when the request fails.
    pub async fn finish(mut self) -> (Result<Response, Error>, History) {
        let outcome = self.session.run(UserInput::History(self.entry)).await;
        (outcome, self.into_history())
    }

    /// Recover ownership of the journal, including committed tool and assistant messages.
    pub fn into_history(self) -> History {
        self.session.into_history()
    }
}
