//! Saving a session never captures the host's execution resources.
use super::{Definition, Prepared, Session, SessionBuilder, agent, clock, skills};
use crate::{Error, SessionSnapshot};

impl Session {
    /// Current conversation id. Fresh sessions receive a new id and snapshots preserve it.
    pub fn conversation_id(&self) -> Option<&str> {
        self.state.conversation_id()
    }

    /// Save history and task memory between runs. The result can be persisted with Serde.
    pub fn snapshot(&self) -> Result<SessionSnapshot, Error> {
        self.state.snapshot()
    }
}

impl SessionBuilder {
    pub(super) fn open_with(self, snapshot: Option<agent::SessionSnapshot>) -> Result<Session, Error> {
        self.initialize(|definition, now| match snapshot {
            Some(saved) => agent::Session::restore(definition, now, saved),
            None => agent::Session::open(definition, now),
        })
    }

    pub(super) fn initialize(
        mut self,
        open: impl FnOnce(&Definition, agent::Moment) -> Result<agent::Session, Error>,
    ) -> Result<Session, Error> {
        let initial = self.initial_memory.take();
        let id = self.conversation.take();
        let Prepared {
            mut resources,
            definition,
            store,
        } = self.prepare()?;
        let mut state = open(&definition, resources.clock.now())?;
        if let Some(input) = initial {
            state.initialize_memory(input)?;
        }
        if let Some(id) = id {
            state.identify(id)?;
        }
        skills::attach(&state, &mut resources.tools);
        state.bind_requests(&mut resources.requests, &clock::Entropy)?;
        state.bind_destination(store)?;
        Ok(Session { state, resources })
    }

    /// Restore a saved conversation, validating its owner and rebinding fresh resources.
    pub fn restore(self, snapshot: SessionSnapshot) -> Result<Session, Error> {
        self.open_with(Some(snapshot))
    }
}
