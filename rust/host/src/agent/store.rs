//! Poll a store operation as part of the run, preserving it while an event read is suspended.
use super::{SessionBuilder, work::Pending};
use crate::{
    Error, MemoryWrite, StoreOptions, StoredMemory,
    core::run_engine::{
        Completion,
        agent::{StoreCall, StoreFailure, StoreOperation},
    },
};
use std::{future::Future, pin::Pin, sync::Arc, time::Duration};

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

impl SessionBuilder {
    /// Bind task memory to the caller's store for every run of this session.
    pub fn memory_store(mut self, options: StoreOptions, store: impl MemoryStore + 'static) -> Self {
        self.store = Some((options, Arc::new(store)));
        self
    }
}

async fn timed<T>(timeout: Option<Duration>, reply: StoreFuture<'_, T>) -> Result<T, StoreFailure> {
    match timeout {
        Some(duration) => tokio::time::timeout(duration, reply)
            .await
            .map_err(|_| StoreFailure::Expired)?,
        None => reply.await,
    }
    .map_err(|_| StoreFailure::Rejected)
}

pub(super) fn dispatch(store: &Option<Arc<dyn MemoryStore>>, call: StoreCall) -> Result<Pending, Error> {
    let store = store.clone().ok_or_else(|| Error::host("missing session store"))?;
    let StoreCall { id, timeout, operation } = call;
    Ok(Pending::Callback(Box::pin(async move {
        match operation {
            StoreOperation::Load { key, max_items } => {
                Completion::loaded_memory(id, timed(timeout, store.load(key, max_items)).await)
            }
            StoreOperation::Commit { key, input } => {
                Completion::saved_memory(id, timed(timeout, store.commit(key, input)).await)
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
