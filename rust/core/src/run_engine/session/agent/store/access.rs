//! Live session task memory. A handle never borrows the session driving its tool.
use super::{Error, MemorySnapshot, Session};
use crate::run_engine::{WireFault, agent::Clock, session::JsonMemory};
use std::sync::Arc;

pub use crate::run_engine::memory::{AgentMemoryItem, AgentMemorySeed};

/// Priority and purpose of one fact in the prompt. Explicit for every new item.
pub type AgentMemoryKind = crate::team::memory::Kind;

/// A session's task memory. Clones access the same live records. Returned
/// items are snapshots. No lock is held while a tool or model is running.
#[derive(Clone)]
pub struct AgentMemory {
    pub(super) data: JsonMemory,
    pub(super) clock: Arc<dyn Clock>,
}

impl Session {
    /// Access session memory using the host clock. Absent if memory is disabled.
    pub fn memory(&self, clock: Arc<dyn Clock>) -> Option<AgentMemory> {
        let data = self.state.memory.as_ref()?.handle().clone();
        Some(AgentMemory { data, clock })
    }
}

impl AgentMemorySeed {
    /// A note without an explicit id. The memory assigns the next available number.
    pub fn new(kind: AgentMemoryKind, content: impl Into<String>) -> Self {
        Self {
            id: None,
            kind,
            content: content.into(),
        }
    }

    /// Set an id. Remembering another note with this id updates the existing item.
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }
}
impl From<&AgentMemoryItem> for AgentMemorySeed {
    fn from(value: &AgentMemoryItem) -> Self {
        Self::new(value.kind, &value.content).id(&value.id)
    }
}

impl AgentMemory {
    /// Add or update a note. Existing ids keep their creation time and position.
    /// The next model step reads the updated prompt.
    pub fn remember(&self, seed: impl Into<AgentMemorySeed>) -> Result<AgentMemoryItem, Error> {
        let seed = seed.into();
        let now = self.clock.now();
        Ok(self
            .data
            .write(|m| m.remember(seed, &now.at).cloned().map_err(WireFault::Run))?)
    }

    /// Remove a note by id. Returns false when the id is absent.
    pub fn forget(&self, id: &str) -> Result<bool, Error> {
        Ok(self.data.write(|m| m.forget(id).map_err(WireFault::Run))?)
    }

    /// Copy the current items in insertion order. Empty for a new memory without a seed.
    pub fn items(&self) -> Result<Vec<AgentMemoryItem>, Error> {
        Ok(self
            .data
            .read(|m| Ok(m.snapshot().items.into_iter().cloned().collect()))?)
    }

    /// Render the pinned task context with a limit in UTF-16 code units.
    /// Pass at least 256 or None for the default budget of 12,000.
    pub fn render(&self, max_chars: impl Into<Option<u64>>) -> Result<String, Error> {
        let raw = max_chars.into().map(crate::run_engine::option_number);
        let max = crate::memory::config::render_budget(raw).map_err(Error::config)?;
        Ok(self.data.read(|m| m.render(max).map_err(WireFault::Run))?)
    }

    /// Capture an independent snapshot for storage. Includes explicit objective state.
    pub fn snapshot(&self) -> Result<MemorySnapshot, Error> {
        Ok(self.data.read(|m| Ok(MemorySnapshot(m.snapshot().into())))?)
    }

    /// Record the original prompt only when the memory has no objective yet.
    pub fn capture_original_objective(&self, input: &crate::model::Message) -> Result<Option<AgentMemoryItem>, Error> {
        let now = self.clock.now();
        Ok(self.data.write(|m| {
            m.capture_once(input, &now.at)
                .map(|row| row.cloned())
                .map_err(WireFault::Run)
        })?)
    }

    /// Update a captured objective when its source prompt changes. Explicit objectives stay intact.
    pub fn rewrite_captured_objective<'a>(
        &self,
        originals: impl IntoIterator<Item = &'a crate::model::Message>,
        rewritten: &crate::model::Message,
    ) -> Result<(), Error> {
        let originals = originals.into_iter().collect::<Vec<_>>();
        let now = self.clock.now();
        Ok(self.data.write(|m| {
            m.rewrite_objective(originals, rewritten, &now.at)
                .map_err(WireFault::Run)
        })?)
    }
}
