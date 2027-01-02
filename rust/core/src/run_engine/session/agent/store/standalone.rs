//! Independent task memory with the same capacity, prompt and revision rules as a session.
use super::{AgentMemory, AgentMemoryConfig, Error, MemorySnapshot, Session};
use crate::run_engine::{WireFault, agent::Clock, memory::Memory, session::memory_storage::Storage};
use std::sync::Arc;

/// Stable reasons a memory binding cannot be used. Successful calls have no error.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MemoryErrorCode {
    /// The snapshot requires an application binding.
    BindingRequired,
    /// The supplied binding would write to a different owner.
    BindingMismatch,
    /// The scope does not name a valid destination.
    InvalidScope,
}

impl MemoryErrorCode {
    /// Public SDK code, also used by the TypeScript binding.
    pub const fn code(self) -> &'static str {
        let [(_, required), (_, mismatch), (_, invalid)] = crate::composition::facade_constants::MEMORY_ERROR_CODES;
        match self {
            Self::BindingRequired => required,
            Self::BindingMismatch => mismatch,
            Self::InvalidScope => invalid,
        }
    }
}

impl AgentMemory {
    /// Start with the given seed and limits. Default settings create empty memory.
    /// The clock supplies UTC timestamps for new entries and subsequent edits.
    pub fn new(config: AgentMemoryConfig, clock: Arc<dyn Clock>) -> Result<Self, Error> {
        config.validate_limits()?;
        let memory = Memory::new(config, &clock.now().at).map_err(WireFault::Run)?;
        Ok(Self::from_records(memory, clock))
    }

    /// Restore independent records with the given limits. The snapshot replaces the seed.
    /// Original timestamps and explicit objective protection survive restoration.
    pub fn from_snapshot(
        snapshot: MemorySnapshot,
        mut config: AgentMemoryConfig,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, Error> {
        config.seed.clear();
        config.validate()?;
        let memory = Memory::restore(config, snapshot.0, &clock.now().at).map_err(WireFault::Run)?;
        Ok(Self::from_records(memory, clock))
    }

    fn from_records(memory: Memory, clock: Arc<dyn Clock>) -> Self {
        Self {
            data: Storage::owned(memory).handle().clone(),
            clock,
        }
    }
}

/// How to start task memory. With neither option a session uses its definition.
pub enum InitialMemory {
    /// Keep a live shared handle until the session is reset.
    Shared(AgentMemory),
    /// Restore a private copy subject to this agent's configured limits.
    Snapshot(MemorySnapshot),
}

impl Session {
    /// Install the initial memory for a newly opened session. With a supplied journal
    /// the first user prompt is captured unless automatic capture is disabled.
    pub fn initialize_memory(&mut self, source: InitialMemory) -> Result<(), Error> {
        self.check_open()?;
        let state = &mut self.state;
        let at = state
            .config
            .initialized_at
            .as_deref()
            .ok_or_else(|| Error::config("missing session timestamp"))?;
        let at = at.to_owned();
        match source {
            InitialMemory::Shared(handle) => state.attach_memory(&handle.data)?,
            InitialMemory::Snapshot(saved) => {
                state
                    .memory
                    .as_mut()
                    .ok_or_else(|| Error::config("task memory is disabled"))?
                    .write(|memory| memory.install_persisted(saved.0, &at).map_err(WireFault::Run))?;
            }
        }
        if state.memory_policy.is_some_and(|policy| policy.auto_capture_objective)
            && let Some(first) = state.log.first_request()
            && let Some(memory) = &mut state.memory
        {
            memory.write(|memory| memory.capture_once(first, &at).map(drop).map_err(WireFault::Run))?;
        }
        Ok(())
    }
}
