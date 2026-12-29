//! Owned persistence for the typed session. A snapshot contains data only. The restoring host
//! supplies the definition, providers, tools, budget overrides and clock again.
use super::{Definition, Error, Moment, Session, SessionConfig};
use crate::run_engine::{history_log, memory};
use serde::{Deserialize, Serialize};

/// A versioned journal and its task memory, suitable for serialization between runs.
///
/// Treat the contents as private conversation data. A restored session has no previous run report.
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionSnapshot {
    version: u8,
    agent_id: String,
    history: history_log::Checkpoint,
    memory: Option<memory::Restored>,
}

impl SessionSnapshot {
    /// The definition that owns this conversation.
    pub fn agent_id(&self) -> &str {
        &self.agent_id
    }

    pub(super) fn apply(self, id: &str, config: &mut SessionConfig) -> Result<(), Error> {
        if self.version != 1 {
            return Err(Error::config("unsupported session snapshot version"));
        }
        if self.agent_id != id {
            return Err(Error::config("session snapshot belongs to another agent"));
        }
        if self.memory.is_some() && config.memory.is_none() {
            return Err(Error::config("session snapshot requires task memory"));
        }
        config.restored_history = Some(self.history.into());
        config.restored_memory = self.memory;
        config.lifecycle_resumed = true;
        Ok(())
    }
}

impl Session {
    /// Capture a settled conversation. Immutable messages are shared until serialization.
    pub fn snapshot(&self) -> Result<SessionSnapshot, Error> {
        self.state.check_admission()?;
        let history = self.state.log.owned_checkpoint(&self.state.waiting)?;
        let memory = self
            .state
            .memory
            .as_ref()
            .map(|storage| storage.read(|memory| Ok(memory.snapshot().into())))
            .transpose()?;
        Ok(SessionSnapshot {
            version: 1,
            agent_id: self.agent_id.clone(),
            history,
            memory,
        })
    }

    /// Check the snapshot and rebuild a session with the supplied definition's capabilities.
    pub fn restore(definition: &Definition, now: Moment, snapshot: SessionSnapshot) -> Result<Self, Error> {
        Self::initialize(definition, now, Some(snapshot))
    }

    pub(super) fn initialize(
        definition: &Definition,
        now: Moment,
        snapshot: Option<SessionSnapshot>,
    ) -> Result<Self, Error> {
        Ok(Self {
            agent_id: definition.id.clone(),
            state: definition.create(now.at, snapshot)?,
            boundary: 0,
            last_report: None,
        })
    }
}
