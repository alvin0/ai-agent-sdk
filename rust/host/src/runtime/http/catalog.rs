//! Share one model discovery across concurrent provider requests.
#[cfg(all(feature = "wire-responses", feature = "wire-openai-chat-completions"))]
mod dual;
use super::{CatalogModel, Error, ProviderConfig};
pub use crate::core::provider_http::discovery::CatalogPolicy;
use crate::core::provider_http::discovery::{self, Cache, Port, Publication, Read};
#[cfg(all(feature = "wire-responses", feature = "wire-openai-chat-completions"))]
pub use dual::{OpenAiApi, OpenAiDualApiAdapter};
use std::{
    convert::Infallible,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard},
};
use tokio::{sync::watch, time::Instant};

type Rows = Arc<[CatalogModel]>;
type Subscriber = watch::Receiver<Option<Rows>>;
type Publisher = watch::Sender<Option<Rows>>;
type Discovery = Pin<Box<dyn Future<Output = Result<Vec<CatalogModel>, Error>> + Send>>;

struct State {
    clock: Instant,
    policy: CatalogPolicy,
    fetch: Box<dyn Fn() -> Discovery + Send + Sync>,
    cache: Mutex<Cache<Rows, Subscriber>>,
}

/// A catalog for one HTTP provider and credential scope. Clones share retained
/// metadata and in-flight work. Dropping a caller cancels only that caller.
/// If the leader is dropped, a follower takes its place.
#[derive(Clone)]
pub struct ProviderCatalog(Arc<State>);

impl ProviderCatalog {
    /// Install an async discovery callback. Discovery is lazy. Use CatalogPolicy::default()
    /// for a five-minute cache with no stale fallback and five seconds of failure backoff.
    pub fn new<F, Fut>(policy: CatalogPolicy, discover: F) -> Self
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Vec<CatalogModel>, Error>> + Send + 'static,
    {
        Self(Arc::new(State {
            clock: Instant::now(),
            policy,
            fetch: Box::new(move || Box::pin(discover())),
            cache: Mutex::new(Cache::new(policy)),
        }))
    }

    /// Resolve a shared snapshot. A failure yields eligible stale rows or an empty catalog.
    /// The returned rows stay valid after a subsequent refresh.
    pub async fn resolve(&self) -> Rows {
        match discovery::resolve(Reader { catalog: self }).await {
            Ok(rows) => rows,
            Err(never) => match never {},
        }
    }

    /// Replace the model list of one named configuration with the current snapshot.
    /// All non-catalog configuration is preserved.
    pub async fn configure(&self, mut config: ProviderConfig) -> ProviderConfig {
        config.models = self.resolve().await.to_vec();
        config
    }

    /// Whether the most recent completed discovery failed. Initially false.
    pub fn failed(&self) -> bool {
        self.lock().failed()
    }

    fn lock(&self) -> MutexGuard<'_, Cache<Rows, Subscriber>> {
        self.0.cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

struct Lease<'a> {
    owner: &'a ProviderCatalog,
    channel: Option<Publisher>,
}

impl Lease<'_> {
    fn settle(&mut self, outcome: Publication<Rows>) -> Option<Rows> {
        let sender = self.channel.take()?;
        let result = self.owner.lock().publish(self.owner.0.clock.elapsed(), outcome);
        if let Some(rows) = &result {
            let _ = sender.send(Some(rows.clone()));
        }
        result
    }
}

impl Drop for Lease<'_> {
    fn drop(&mut self) {
        self.settle(Publication::Aborted);
    }
}

struct Reader<'a> {
    catalog: &'a ProviderCatalog,
}

impl<'a> Port for Reader<'a> {
    type Error = Infallible;
    type Models = Rows;
    type Wait = Subscriber;
    type Lease = Lease<'a>;

    async fn admit(&self) -> Result<Read<Rows, Subscriber, Lease<'a>>, Infallible> {
        Ok(self.catalog.lock().read(self.catalog.0.clock.elapsed(), || {
            let (sender, receiver) = watch::channel(None);
            (
                Lease {
                    owner: self.catalog,
                    channel: Some(sender),
                },
                receiver,
            )
        }))
    }

    async fn follow(&self, mut receiver: Subscriber) -> Result<Option<Rows>, Infallible> {
        let _ = receiver.changed().await;
        Ok(receiver.borrow_and_update().clone())
    }

    async fn load(&self, _: &Lease<'a>) -> Result<Option<Rows>, Infallible> {
        let state = &self.catalog.0;
        Ok(state.policy.discovered((state.fetch)().await))
    }

    async fn publish(&self, mut lease: Lease<'a>, outcome: Publication<Rows>) -> Result<Rows, Infallible> {
        Ok(lease.settle(outcome).unwrap_or_default())
    }
}
