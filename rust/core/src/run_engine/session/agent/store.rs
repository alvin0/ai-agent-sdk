//! Application store requests. The run owns the revision, validation and write eligibility.
use super::super::runtime_memory::{FailureFacts, Load, Request, Save};
use super::{Error, Session};
use crate::run_engine::{Completion, Effect, EffectId, memory::Restored};
use serde::{Deserialize, Serialize};
use std::time::Duration;

mod access;
mod binding;
pub use binding::*;
mod standalone;
pub use crate::run_engine::memory::AgentMemoryConfig;
pub use standalone::{InitialMemory, MemoryErrorCode};

/// Resolve optional memory settings before building an agent. None selects the default limits
/// with automatic objective capture and no seeds.
pub fn resolve_memory_config(input: Option<AgentMemoryConfig>) -> Result<AgentMemoryConfig, Error> {
    let config = input.unwrap_or_default();
    config.validate()?;
    Ok(config)
}
pub use access::{AgentMemory, AgentMemoryItem, AgentMemoryKind, AgentMemorySeed};

/// Options for a store with an application-owned key.
pub struct StoreOptions {
    /// Stable key of the conversation.
    pub key: String,
    /// An unavailable store fails the run when set.
    pub required: bool,
    /// Deadline applied separately to each load and commit.
    pub timeout: Option<Duration>,
}

/// Owned task memory that can be persisted or returned on a later load.
#[derive(Clone, Deserialize, Serialize)]
#[serde(transparent)]
pub struct MemorySnapshot(pub(in crate::run_engine) Restored);

impl std::fmt::Debug for MemorySnapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemorySnapshot").finish_non_exhaustive()
    }
}

/// A loaded record and the revision needed to replace it.
#[derive(Clone)]
pub struct StoredMemory {
    /// Validated before installation in the session.
    pub snapshot: MemorySnapshot,
    /// Nonempty revision issued by the store.
    pub revision: String,
}

/// Contents of a compare-and-swap write.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryWrite {
    /// Snapshot from this run.
    #[serde(serialize_with = "MemorySnapshot::write")]
    pub snapshot: MemorySnapshot,
    /// A missing revision means this record must be created.
    pub expected_revision: Option<String>,
}

/// A request to read or conditionally write task memory.
#[derive(Serialize)]
#[serde(tag = "action", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum StoreOperation {
    /// Read the record for this key.
    Load {
        /// Owner of the record.
        key: String,
        /// Maximum number of items in an accepted snapshot.
        max_items: usize,
    },
    /// Commit a snapshot with a revision check.
    Commit {
        /// Owner of the record.
        key: String,
        /// Contents to compare and write.
        input: MemoryWrite,
    },
}

/// A store operation with its deadline and continuation.
pub struct StoreCall {
    /// Correlates the result with its issuing run.
    pub id: EffectId,
    /// Duration before the operation must be cancelled.
    pub timeout: Option<Duration>,
    /// Work for the store.
    pub operation: StoreOperation,
}

/// Receipt for an unavailable or interrupted store.
pub enum StoreFailure {
    /// The store rejected the operation.
    Rejected,
    /// The deadline expired after dispatch.
    Expired,
}

impl Session {
    /// Attach a store before starting a conversation.
    pub fn bind_store(&mut self, options: StoreOptions) -> Result<(), Error> {
        self.bind_destination(Some(options.try_into()?))
    }
}

impl StoreCall {
    /// Child signal cancelled by the caller, with an independent per-operation deadline.
    pub fn signal(&self, parent: &super::Cancel) -> super::Cancel {
        parent.model_signal()
    }
}

impl Effect {
    /// Take the typed work of a memory-store effect.
    pub fn store_call(self) -> Result<StoreCall, Error> {
        let Self::MemoryStore { id, request } = self else {
            return Err(Error::host("expected memory store effect"));
        };
        let (timeout, operation) = match request {
            Request::Load {
                key,
                max_items,
                timeout_ms,
                ..
            } => (timeout_ms, StoreOperation::Load { key, max_items }),
            Request::Commit {
                key, input, timeout_ms, ..
            } => (timeout_ms, StoreOperation::Commit { key, input: *input }),
        };
        Ok(StoreCall {
            id,
            operation,
            timeout: timeout.map(|ms| Duration::from_millis(u64::from(ms))),
        })
    }
}

impl Completion {
    /// Return a record, a missing key or a store failure.
    pub fn loaded_memory(id: EffectId, reply: Result<Option<StoredMemory>, StoreFailure>) -> Self {
        let result = match reply {
            Ok(None) => Load::NotFound,
            Ok(Some(record)) => Load::Record(record),
            Err(error) => Load::Failed {
                facts: FailureFacts::store(error),
            },
        };
        Self::MemoryStoreLoaded { id, result }
    }

    /// Complete a conditional write with a new revision.
    pub fn saved_memory(id: EffectId, reply: Result<String, StoreFailure>) -> Self {
        let result = match reply {
            Ok(revision) => Save::Committed { revision },
            Err(error) => Save::Failed {
                facts: FailureFacts::store(error),
            },
        };
        Self::MemoryStoreSaved { id, result }
    }
}
