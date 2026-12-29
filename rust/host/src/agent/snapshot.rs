//! Saving a session never captures the host's execution resources.
use super::{Session, SessionBuilder};
use crate::{Error, SessionSnapshot};

impl Session {
    /// Save history and task memory between runs. The result can be persisted with Serde.
    pub fn snapshot(&self) -> Result<SessionSnapshot, Error> {
        self.state.snapshot()
    }
}

impl SessionBuilder {
    /// Restore a saved conversation, validating its owner and rebinding fresh resources.
    pub fn restore(self, snapshot: SessionSnapshot) -> Result<Session, Error> {
        self.open_with(Some(snapshot))
    }
}
