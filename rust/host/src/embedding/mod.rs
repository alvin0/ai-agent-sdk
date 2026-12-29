//! Typed embeddings on Tokio. Each call has its own concurrency budget.
//! An optional shared semaphore caps simultaneous sends across models and calls.
mod builder;
mod driver;
mod output;

use std::{future::Future, pin::Pin, sync::Arc};
use tokio::sync::{Semaphore, watch};

pub use ai_agent_sdk_core::embedding::engine::{
    Cancellation, Counters, Coverage, EmbeddingError, Issue, Limits, Profile, ProviderError, Purpose, RetryPolicy,
    Settings, Truncation, Usage, Warning,
};
pub use ai_agent_sdk_core::execution::retry::RetryBackoff;
pub use builder::EmbeddingBuilder;
pub use output::{Embedding, EmbeddingMany};

/// An application-defined transport for one physical batch.
pub trait EmbeddingProvider: Send + Sync + 'static {
    /// Perform exactly one attempt. The SDK handles retries and validates the result.
    fn embed_batch(&self, batch: EmbeddingBatch) -> impl Future<Output = Result<BatchResult, ProviderError>> + Send;
}

/// Text and original position of a provider input.
#[derive(Clone, Debug)]
pub struct Item {
    /// Zero-based position in the logical call.
    pub index: u32,
    /// Shared across retries.
    pub text: Arc<str>,
}

/// One physical provider request.
#[derive(Debug)]
pub struct EmbeddingBatch {
    /// Captured route and options.
    pub settings: Arc<Settings>,
    /// Retrieval recipe selected by the caller.
    pub purpose: Purpose,
    /// Items in input order, excluding cache hits.
    pub items: Vec<Item>,
    /// Plan ordinal, starting at zero.
    pub batch_index: u32,
    /// Send number, starting at one.
    pub attempt: u32,
    /// Measured UTF-8 size.
    pub bytes: f64,
    /// Estimated token count.
    pub estimated_tokens: f64,
}

/// One vector in a provider reply.
#[derive(Debug)]
pub struct Vector {
    /// Original input position.
    pub index: u32,
    /// Exact coordinates returned by the provider.
    pub values: Vec<f64>,
    /// The provider reported truncation.
    pub truncated: bool,
}

impl Vector {
    /// A vector with no truncation reported.
    pub fn new(index: u32, values: Vec<f64>) -> Self {
        Self {
            index,
            values,
            truncated: false,
        }
    }
}

/// A single successful attempt, in provider response order.
#[derive(Debug, Default)]
pub struct BatchResult {
    /// One vector for each input, identified by its original index.
    pub vectors: Vec<Vector>,
    /// Absent when the provider did not report usage.
    pub usage: Option<Counters>,
    /// Provider advisories.
    pub warnings: Vec<Warning>,
}

/// Stored vector with its compatibility identity.
pub struct CacheEntry {
    /// Space of the cached vector.
    pub space: String,
    /// Owned coordinates.
    pub values: Vec<f64>,
}

/// Asynchronous store operation.
pub type CacheFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Optional best-effort cache. Report unreadable entries as absent.
pub trait EmbeddingCache: Send + Sync {
    /// Read the entry for this scoped digest.
    fn get<'a>(&'a self, key: &'a str) -> CacheFuture<'a, Option<CacheEntry>>;
    /// Store a snapshot. Persistence failures must not fail a provider call.
    fn set<'a>(&'a self, key: &'a str, space: &'a str, values: &'a [f64]) -> CacheFuture<'a, ()>;
}

/// Thread-safe cancellation of a logical call. Clones share the same signal.
#[derive(Clone, Debug)]
pub struct Cancel(watch::Sender<bool>);

impl Default for Cancel {
    fn default() -> Self {
        Self(watch::channel(false).0)
    }
}

impl Cancel {
    /// Interrupt provider work, cache access, permit acquisition and retry timers.
    pub fn cancel(&self) {
        self.0.send_replace(true);
    }

    /// Whether cancellation was requested.
    pub fn is_cancelled(&self) -> bool {
        *self.0.borrow()
    }
}

/// Per-call overrides. A requested space takes precedence over the handle default.
#[derive(Default)]
pub struct CallOptions {
    /// Expected space for this call.
    pub expected_space: Option<String>,
    /// A cancellation signal for this operation.
    pub cancel: Cancel,
}

type SendFuture = Pin<Box<dyn Future<Output = Result<BatchResult, ProviderError>> + Send>>;
type Dispatch = dyn Fn(EmbeddingBatch) -> SendFuture + Send + Sync;

/// A reusable model. Clones share the provider, store and optional physical send limit.
#[derive(Clone)]
pub struct EmbeddingModel {
    settings: Arc<Settings>,
    dispatch: Arc<Dispatch>,
    cache: Option<Arc<dyn EmbeddingCache>>,
    limiter: Option<Arc<Semaphore>>,
}

impl EmbeddingModel {
    /// Configure a provider route and model.
    pub fn builder(provider: impl Into<String>, model: impl Into<String>) -> EmbeddingBuilder {
        EmbeddingBuilder::new(Settings::new(provider, model))
    }

    /// Embed a single text.
    pub async fn embed(&self, text: impl Into<Arc<str>>, purpose: Purpose) -> Result<Embedding, EmbeddingError> {
        self.embed_many([text.into()], purpose).await?.single()
    }

    /// Embed a collection, preserving the caller's order.
    pub async fn embed_many(
        &self,
        texts: impl IntoIterator<Item = impl Into<Arc<str>>>,
        purpose: Purpose,
    ) -> Result<EmbeddingMany, EmbeddingError> {
        self.embed_with(texts, purpose, CallOptions::default()).await
    }

    /// Embed texts with an explicit cancellation signal and optional space requirement.
    pub async fn embed_with(
        &self,
        texts: impl IntoIterator<Item = impl Into<Arc<str>>>,
        purpose: Purpose,
        options: CallOptions,
    ) -> Result<EmbeddingMany, EmbeddingError> {
        let texts = texts.into_iter().map(Into::into).collect();
        driver::execute(self, texts, purpose, options).await
    }
}
