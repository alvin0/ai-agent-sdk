//! Session binding validation, shared with composition.
use super::{Error, MemoryErrorCode, Session, StoreOptions};
use crate::run_engine::session::{commands, runtime_memory::Config};
use std::time::Duration;

pub use crate::composition::facade_constants::MEMORY_STORE_API_VERSION;
pub use crate::run_engine::session::runtime_memory::{Requirement as MemoryRequirement, Scope as MemoryScope};

/// Kind tag of a task memory store.
pub const MEMORY_STORE_KIND: &str = "memory-store";

impl MemoryErrorCode {
    /// Public diagnostic associated with this binding failure.
    pub const fn message(self) -> &'static str {
        match self {
            Self::BindingRequired => "The persisted memory binding must be supplied to resume this session",
            Self::BindingMismatch => "The supplied memory binding does not match the persisted session",
            Self::InvalidScope => "Memory scope is invalid",
        }
    }

    pub(crate) fn check(saved: Option<&str>, supplied: Option<&str>) -> Result<(), Self> {
        match (saved, supplied) {
            (None, None) => Ok(()),
            (Some(id), _) if !Config::valid_id(id) => Err(Self::BindingMismatch),
            (Some(_), None) => Err(Self::BindingRequired),
            (Some(saved), Some(id)) if saved == id => Ok(()),
            _ => Err(Self::BindingMismatch),
        }
    }
}

impl MemoryScope {
    /// Scope discriminator. Each conversation is isolated unless explicitly shared.
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Conversation { .. } => "conversation",
            Self::Fixed { .. } => "fixed",
        }
    }

    /// Fixed key, absent for a conversation scope.
    pub fn key(&self) -> Option<&str> {
        if let Self::Fixed { key } = self {
            Some(key)
        } else {
            None
        }
    }

    /// Namespace, absent for a shared fixed key.
    pub fn namespace(&self) -> Option<&str> {
        if let Self::Conversation { namespace } = self {
            Some(namespace)
        } else {
            None
        }
    }

    /// Only fixed keys are shared across sessions.
    pub const fn shared_across_sessions(&self) -> bool {
        matches!(self, Self::Fixed { .. })
    }

    /// Give each agent and conversation its own record in this namespace.
    pub fn conversation(namespace: impl Into<String>) -> Self {
        Self::Conversation {
            namespace: namespace.into(),
        }
    }

    /// Explicitly allow sharing one fixed key across sessions.
    pub fn shared(key: impl Into<String>) -> Self {
        Self::Fixed { key: key.into() }
    }
}

/// Which records the session may access. By default sessions have no store.
#[derive(Clone)]
pub struct MemoryDestination(Config);

impl MemoryDestination {
    /// Select an owner, scope and availability policy. No timeout unless supplied.
    pub fn new(id: impl Into<String>, scope: MemoryScope, requirement: MemoryRequirement) -> Result<Self, Error> {
        Config::scoped(id.into(), scope, requirement).map(Self)
    }

    /// Reject invalid identifiers before attaching the callbacks.
    pub fn check_store_id(id: &str) -> Result<(), Error> {
        Config::valid_id(id)
            .then_some(())
            .ok_or_else(|| Error::config("Invalid bounded composition text"))
    }

    /// Set a deadline per read or conditional write. Rounded up to milliseconds.
    pub fn timeout(mut self, timeout: Duration) -> Result<Self, Error> {
        self.0.set_timeout(timeout)?;
        Ok(self)
    }

    /// Identity required when restoring snapshots.
    pub fn binding_id(&self) -> &str {
        &self.0.binding_id
    }

    /// Key selection policy, evaluated again on reset.
    pub fn scope(&self) -> &MemoryScope {
        &self.0.scope
    }

    /// Whether a store failure fails the run.
    pub fn requirement(&self) -> MemoryRequirement {
        self.0.requirement
    }
}

impl Session {
    /// Supply an explicit conversation id before request binding. Otherwise a new id
    /// is drawn for a fresh session and the existing id is reused on restore.
    pub fn identify(&mut self, id: String) -> Result<(), Error> {
        if self.session_id.is_some() || !super::super::options::creation::valid_id(&id) {
            return Err(Error::config(
                crate::agent_definition::session_options::INVALID_CONVERSATION,
            ));
        }
        self.session_id = Some(id);
        Ok(())
    }

    /// Bind an application store after request identity has been resolved.
    /// Restored sessions check the binding even when no store is supplied.
    pub fn bind_destination(&mut self, destination: Option<MemoryDestination>) -> Result<(), Error> {
        self.check_open()?;
        if let Some(saved) = &self.restored_binding {
            MemoryErrorCode::check(
                saved.as_deref(),
                destination.as_ref().map(MemoryDestination::binding_id),
            )
            .map_err(Error::MemoryBinding)?;
        }
        if let Some(destination) = destination {
            let binding = commands::MemoryBinding {
                config: destination.0.clone(),
                agent_id: self.agent_id.clone(),
                conversation_id: self.session_id.clone().unwrap_or_default(),
            };
            self.state.memory_binding = self.state.prepare_memory_binding(Some(binding))?;
            self.destination = Some(destination);
        }
        Ok(())
    }
}

impl TryFrom<StoreOptions> for MemoryDestination {
    type Error = Error;
    fn try_from(options: StoreOptions) -> Result<Self, Error> {
        Config::fixed(options).map(Self)
    }
}
