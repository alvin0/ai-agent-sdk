//! Poll a store operation as part of the run, preserving it while an event read is suspended.
mod definition;
mod port;
use super::{Resources, SessionBuilder, work::Pending};
use crate::{
    Error, MemoryWrite, StoreOptions, StoredMemory,
    core::run_engine::{
        Completion,
        agent::{StoreCall, StoreOperation},
    },
};
pub use definition::*;
use port::timed;
pub(super) use port::{Port, Setup};
use std::{future::Future, pin::Pin, sync::Arc};

/// A store may borrow its implementation while serving a request.
pub type StoreFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, Error>> + Send + 'a>>;

/// Task memory shared between sessions. Dropping a future cancels the wait.
/// A dropped write may have completed at the store. Always check the expected revision.
pub trait MemoryStore: Send + Sync {
    /// Return the current revision and contents, or None for a missing key.
    fn load(&self, key: String, max_items: usize) -> StoreFuture<'_, Option<StoredMemory>>;
    /// Replace a matching revision or create an absent record and return the new revision.
    fn commit(&self, key: String, write: MemoryWrite) -> StoreFuture<'_, String>;
}

/// System clock used by default for session timestamps. Standalone memory may use a custom clock.
pub fn system_clock() -> Arc<dyn crate::Clock> {
    Arc::new(super::clock::System::default())
}

impl super::AgentBuilder {
    /// Give new sessions this store by default. With no binding task memory is local.
    pub fn memory_binding(mut self, binding: MemoryBinding) -> Self {
        self.binding = Some(binding);
        self
    }
}

impl SessionBuilder {
    /// Keep task memory local even if this agent has a default store.
    pub fn without_memory_store(mut self) -> Self {
        self.store = None;
        self
    }

    /// Select the conversation id on a new session. Otherwise generated on open.
    pub fn conversation_id(mut self, id: impl Into<String>) -> Self {
        self.conversation = Some(id.into());
        self
    }

    /// Use these store callbacks and key policy for this session, overriding any agent default.
    pub fn memory_binding(mut self, binding: MemoryBinding) -> Self {
        self.store = Some(Setup::Named(binding));
        self
    }

    /// Use a live task memory until reset. The default creates a private memory.
    pub fn shared_memory(mut self, memory: crate::AgentMemory) -> Self {
        self.initial_memory = Some(super::agent::InitialMemory::Shared(memory));
        self
    }

    /// Begin with a private copy of a task memory snapshot. Its items replace any definition seed.
    pub fn memory_snapshot(mut self, snapshot: crate::MemorySnapshot) -> Self {
        self.initial_memory = Some(super::agent::InitialMemory::Snapshot(snapshot));
        self
    }

    /// Bind task memory to the caller's store for every run of this session.
    pub fn memory_store(mut self, options: StoreOptions, store: impl MemoryStore + 'static) -> Self {
        self.store = Some(Setup::Fixed(options, Arc::new(store)));
        self
    }
}

pub(super) fn dispatch(host: &Resources, call: StoreCall, parent: crate::Cancel) -> Result<Pending, Error> {
    let store = host.store.clone().ok_or_else(|| Error::host("missing session store"))?;
    let signal = call.signal(&parent);
    let options = MemoryStoreOptions {
        signal: signal.clone(),
        logger: host.owner.as_ref().and_then(|owner| owner.logger.clone()),
        max_items: None,
    };
    let StoreCall { id, timeout, operation } = call;
    Ok(Pending::Callback(Box::pin(async move {
        match operation {
            StoreOperation::Load { key, max_items } => {
                Completion::loaded_memory(id, timed(timeout, signal, store.load(key, max_items, options)).await)
            }
            StoreOperation::Commit { key, input } => {
                Completion::saved_memory(id, timed(timeout, signal, store.commit(key, input, options)).await)
            }
        }
    })))
}

impl super::Session {
    /// Access live task memory. Disabled sessions return None. Clones
    /// can be used from a tool while the session runs.
    pub fn memory(&self) -> Option<crate::AgentMemory> {
        self.state.memory(self.resources.clock.clone())
    }
}
