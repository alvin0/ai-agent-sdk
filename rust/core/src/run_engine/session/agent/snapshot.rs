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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    skills: Option<crate::skill::provider::SavedSkills>,
    agent_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    memory_binding_id: Option<String>,
    #[serde(alias = "conversationId", default, skip_serializing_if = "Option::is_none")]
    session_id: Option<String>,
    history: history_log::Checkpoint,
    memory: Option<memory::Restored>,
}

impl SessionSnapshot {
    /// Required binding id, absent when the session has no memory store.
    pub fn memory_binding_id(&self) -> Option<&str> {
        self.memory_binding_id.as_deref()
    }

    /// Pending or activated skills in snapshot order. None before activation.
    pub fn skills(&self) -> Option<&crate::skill::provider::SavedSkills> {
        self.skills.as_ref()
    }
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
    /// Conversation identifier after request binding, absent for an unbound session.
    pub fn conversation_id(&self) -> Option<&str> {
        self.session_id.as_deref()
    }

    pub(in crate::run_engine::session) fn team_identity(&mut self, template: &mut super::RequestTemplate, id: &str) {
        self.session_id = Some(id.into());
        template.session_id.clone_from(&self.session_id);
    }

    pub(in crate::run_engine::session) fn inject_team_message(
        &mut self,
        msg: crate::model::Message,
    ) -> Result<(), Error> {
        self.state.inject_message(msg)?;
        Ok(())
    }

    /// Reuse the snapshot identity, or draw one for a fresh session or a legacy snapshot.
    /// Bind it once for all model and summary requests made from this template.
    pub fn bind_requests(
        &mut self,
        template: &mut super::RequestTemplate,
        random: &dyn super::Random,
    ) -> Result<(), Error> {
        self.ensure_identity(random)?;
        template.session_id.clone_from(&self.session_id);
        Ok(())
    }

    pub(super) fn ensure_identity(&mut self, random: &dyn super::Random) -> Result<(), Error> {
        if self.session_id.is_none() {
            let mut bytes = [0; 16];
            random.fill(&mut bytes)?;
            self.session_id = Some(format!("{:032x}", u128::from_be_bytes(bytes)));
        }
        Ok(())
    }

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
            skills: self.skills.as_deref().and_then(super::skills::State::saved),
            session_id: self.session_id.clone(),
            agent_id: self.agent_id.clone(),
            memory_binding_id: self.state.memory_binding.as_ref().map(|owner| owner.id.clone()),
            history,
            memory,
        })
    }

    /// Check the snapshot and rebuild a session with the supplied definition's capabilities.
    pub fn restore(definition: &Definition, now: Moment, snapshot: SessionSnapshot) -> Result<Self, Error> {
        Self::initialize(definition, now, Some(snapshot), None)
    }

    pub(super) fn initialize(
        definition: &Definition,
        now: Moment,
        mut snapshot: Option<SessionSnapshot>,
        history: Option<crate::run_engine::History>,
    ) -> Result<Self, Error> {
        let session_id = snapshot.as_ref().and_then(|value| value.session_id.clone());
        if session_id
            .as_deref()
            .is_some_and(|id| !super::options::creation::valid_id(id))
        {
            return Err(Error::config(
                crate::agent_definition::session_options::INVALID_CONVERSATION,
            ));
        }
        Ok(Self {
            destination: None,
            restored_binding: snapshot.as_mut().map(|saved| saved.memory_binding_id.take()),
            skills: super::skills::State::open(definition, snapshot.as_mut().and_then(|s| s.skills.take()))?,
            programs: definition.program_config()?.map(Box::new),
            session_id,
            agent_id: definition.id.clone(),
            request_settings: definition.into(),
            state: definition.create(now.at, snapshot, history)?,
            boundary: 0,
            last_report: None,
            last_outcome: None,
            closed: false,
            instruction_units: definition.instructions.len(),
            hook_message_events: definition.callbacks.hook_message_events,
        })
    }
}
