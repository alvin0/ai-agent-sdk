//! A named store and its per-operation execution context.
use super::StoreFuture;
use crate::{
    Cancel, Error, MemoryDestination, MemoryRequirement, MemoryScope, MemorySnapshot, StoredMemory,
    observability::{LogLevel, Logger},
};
use std::{future::Future, sync::Arc};

/// Per-operation capabilities. Dropping an unfinished operation cancels its signal.
pub struct MemoryStoreOptions {
    /// A fresh signal for this operation.
    pub signal: Cancel,
    /// The runtime logger, if configured. With no logger, logging is a no-op.
    pub logger: Option<Logger>,
    /// Maximum records accepted on load. Not applied to commits.
    pub max_items: Option<usize>,
}

impl MemoryStoreOptions {
    /// Log metadata with the runtime logger if installed.
    pub fn log(&self, level: LogLevel, text: &str) -> Result<(), Error> {
        if let Some(logger) = &self.logger {
            logger
                .log(level, text)
                .map_err(|error| Error::host(error.to_string()))?;
        }
        Ok(())
    }
}

/// A loaded snapshot and its revision. A missing key is represented by None.
pub type MemoryLoadResult = StoredMemory;

/// Conditional write. An absent expected revision requires creation.
pub struct MemoryCommitInput {
    /// Resolved storage key.
    pub key: String,
    /// Snapshot from this run.
    pub snapshot: MemorySnapshot,
    /// None for an absent record, otherwise the last loaded revision.
    pub expected_revision: Option<String>,
}

/// New revision after a successful commit.
pub struct MemoryCommitResult {
    /// Nonempty opaque revision issued by the store.
    pub revision: String,
}

type Callback<T, U> = Arc<dyn Fn(T, MemoryStoreOptions) -> StoreFuture<'static, U> + Send + Sync>;

/// A versioned memory store with application-supplied callbacks. Clones share the callbacks.
#[derive(Clone)]
pub struct MemoryStoreDefinition {
    id: String,
    load: Callback<String, Option<MemoryLoadResult>>,
    commit: Callback<MemoryCommitInput, MemoryCommitResult>,
}

/// Validate a store id and bind its async callbacks. No I/O until the first run.
pub fn define_memory_store<L, C>(
    id: impl Into<String>,
    load: impl Fn(String, MemoryStoreOptions) -> L + Send + Sync + 'static,
    commit: impl Fn(MemoryCommitInput, MemoryStoreOptions) -> C + Send + Sync + 'static,
) -> Result<MemoryStoreDefinition, Error>
where
    L: Future<Output = Result<Option<MemoryLoadResult>, Error>> + Send + 'static,
    C: Future<Output = Result<MemoryCommitResult, Error>> + Send + 'static,
{
    let id = id.into();
    MemoryDestination::check_store_id(&id)?;
    Ok(MemoryStoreDefinition {
        id,
        load: Arc::new(move |key, context| Box::pin(load(key, context))),
        commit: Arc::new(move |input, context| Box::pin(commit(input, context))),
    })
}

impl MemoryStoreDefinition {
    /// Caller-supplied store identifier.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// API version implemented by this store.
    pub const fn api_version(&self) -> u32 {
        crate::MEMORY_STORE_API_VERSION
    }

    /// Store discriminator shared with the other bindings.
    pub const fn kind(&self) -> &'static str {
        crate::core::run_engine::agent::MEMORY_STORE_KIND
    }

    /// Load the given key. A missing record returns None.
    pub fn load(&self, key: String, options: MemoryStoreOptions) -> StoreFuture<'static, Option<MemoryLoadResult>> {
        (self.load)(key, options)
    }

    /// Commit a conditional write, returning the new revision.
    pub fn commit(
        &self,
        input: MemoryCommitInput,
        options: MemoryStoreOptions,
    ) -> StoreFuture<'static, MemoryCommitResult> {
        (self.commit)(input, options)
    }
}

/// Named store with the destination and failure policy captured for each session.
#[derive(Clone)]
pub struct MemoryBinding {
    /// Application callbacks. Clones share their implementation.
    pub store: MemoryStoreDefinition,
    destination: MemoryDestination,
}

impl MemoryBinding {
    /// Choose the store, persisted id, key policy and availability requirement. No deadline by default.
    pub fn new(
        store: MemoryStoreDefinition,
        id: impl Into<String>,
        scope: MemoryScope,
        requirement: MemoryRequirement,
    ) -> Result<Self, Error> {
        Ok(Self {
            store,
            destination: MemoryDestination::new(id, scope, requirement)?,
        })
    }

    /// Set a timeout per read or conditional write. No deadline by default.
    pub fn timeout(mut self, timeout: std::time::Duration) -> Result<Self, Error> {
        self.destination = self.destination.timeout(timeout)?;
        Ok(self)
    }

    /// Identifier persisted with the session.
    pub fn binding_id(&self) -> &str {
        self.destination.binding_id()
    }

    /// Scope selected at construction.
    pub fn scope(&self) -> &MemoryScope {
        self.destination.scope()
    }

    /// Failure policy selected at construction.
    pub fn requirement(&self) -> MemoryRequirement {
        self.destination.requirement()
    }

    /// Resolved binding id, scope and availability requirement.
    pub fn destination(&self) -> &MemoryDestination {
        &self.destination
    }
}
