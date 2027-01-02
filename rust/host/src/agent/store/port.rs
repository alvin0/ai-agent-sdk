//! Execute the same typed store effects against named stores and the original fixed-key trait.
use super::{MemoryBinding, MemoryStore, MemoryStoreOptions, StoreFuture};
use crate::{
    Cancel, Error, MemoryCommitInput, MemoryDestination, MemoryWrite, StoreOptions, StoredMemory,
    core::run_engine::agent::StoreFailure,
};
use std::{sync::Arc, time::Duration};

#[derive(Clone)]
pub(in crate::agent) enum Port {
    Fixed(Arc<dyn MemoryStore>),
    Named(MemoryBinding),
}

pub(in crate::agent) enum Setup {
    Fixed(StoreOptions, Arc<dyn MemoryStore>),
    Named(MemoryBinding),
}

impl Setup {
    pub(in crate::agent) fn prepare(self) -> Result<(MemoryDestination, Port), Error> {
        Ok(match self {
            Self::Fixed(options, store) => (options.try_into()?, Port::Fixed(store)),
            Self::Named(binding) => (binding.destination().clone(), Port::Named(binding)),
        })
    }
}

impl Port {
    pub(super) fn load(
        &self,
        key: String,
        max_items: usize,
        mut options: MemoryStoreOptions,
    ) -> StoreFuture<'_, Option<StoredMemory>> {
        match self {
            Self::Fixed(store) => store.load(key, max_items),
            Self::Named(binding) => {
                options.max_items = Some(max_items);
                binding.store.load(key, options)
            }
        }
    }

    pub(super) fn commit(
        &self,
        key: String,
        write: MemoryWrite,
        options: MemoryStoreOptions,
    ) -> StoreFuture<'_, String> {
        match self {
            Self::Fixed(store) => store.commit(key, write),
            Self::Named(binding) => {
                let input = MemoryCommitInput {
                    key,
                    snapshot: write.snapshot,
                    expected_revision: write.expected_revision,
                };
                let reply = binding.store.commit(input, options);
                Box::pin(async move { Ok(reply.await?.revision) })
            }
        }
    }
}

struct Scope(Option<Cancel>);

impl Drop for Scope {
    fn drop(&mut self) {
        if let Some(signal) = self.0.take() {
            signal.cancel("memory operation cancelled");
        }
    }
}

pub(super) async fn timed<T>(
    timeout: Option<Duration>,
    signal: Cancel,
    mut reply: StoreFuture<'_, T>,
) -> Result<T, StoreFailure> {
    let mut scope = Scope(Some(signal));
    let result = match timeout {
        Some(duration) => tokio::time::timeout(duration, &mut reply)
            .await
            .map_err(|_| StoreFailure::Expired)?,
        None => (&mut reply).await,
    };
    scope.0 = None;
    result.map_err(|_| StoreFailure::Rejected)
}
