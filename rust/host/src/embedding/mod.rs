//! Typed embeddings on Tokio. Each call has its own concurrency budget.
//! An optional shared semaphore caps simultaneous sends across models and calls.
mod builder;
mod http;
pub use http::{EmbeddingEndpoint, EmbeddingSpec, HttpEmbedding, HttpReply, Service};
mod counts;
mod evidence;
mod profile;
pub use evidence::{CounterKey, UsageValidation};
pub use profile::EmbeddingProfile;
mod ports;
pub use crate::Cancel;
use crate::{Clock, Random};
use ai_agent_sdk_core::embedding::engine::Settings;
pub use counts::{Counters, Limits, Usage};
mod driver;
mod output;

use std::{future::Future, pin::Pin, sync::Arc};
use tokio::sync::Semaphore;

pub use ai_agent_sdk_core::embedding::engine::{
    Cancellation, Coverage, EmbeddingError, Issue, ProviderError, Purpose, RetryPolicy, Truncation, Warning,
};
pub use ai_agent_sdk_core::execution::retry::RetryBackoff;
pub use builder::EmbeddingBuilder;
pub use output::{Embedding, EmbeddingMany};

/// An application-defined transport for one physical batch.
pub trait EmbeddingProvider: Send + Sync + 'static {
    /// Capture call-scoped credentials before any cache reads. The returned provider
    /// handles every batch and retry of this call. Defaults to sharing the original.
    fn prepare(self: Arc<Self>) -> impl Future<Output = Result<Arc<Self>, ProviderError>> + Send
    where
        Self: Sized,
    {
        std::future::ready(Ok(self))
    }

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

/// Input to one physical request. Item indexes refer to the original call.
pub struct EmbeddingBatch {
    /// Model selected for this handle.
    pub model: Arc<str>,
    /// Requested output width, if any.
    pub dimensions: Option<u32>,
    /// How to handle inputs beyond the provider limit.
    pub truncation: Truncation,
    /// Requested recipe.
    pub purpose: Purpose,
    /// Only texts in this batch.
    pub items: Vec<Item>,
    /// Shared cancellation signal for the logical call.
    pub cancel: Cancel,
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
type Preparation = Pin<Box<dyn Future<Output = Result<Arc<Dispatch>, ProviderError>> + Send>>;

#[derive(Clone)]
pub(crate) struct SharedEmbedding(Arc<dyn Fn() -> Preparation + Send + Sync>);

impl SharedEmbedding {
    pub(crate) fn new(provider: impl EmbeddingProvider) -> Self {
        let provider = Arc::new(provider);
        Self(Arc::new(move || Box::pin(prepare_batches(provider.clone()))))
    }

    fn prepare(&self) -> Preparation {
        (self.0)()
    }
}

async fn prepare_batches(provider: Arc<impl EmbeddingProvider>) -> Result<Arc<Dispatch>, ProviderError> {
    let prepared = provider.prepare().await?;
    Ok(Arc::new(move |batch| {
        let prepared = prepared.clone();
        Box::pin(async move { prepared.embed_batch(batch).await })
    }))
}

/// A reusable model. Clones share the provider, store and optional physical send limit.
#[derive(Clone)]
pub struct EmbeddingModel {
    settings: Arc<Settings>,
    dimensions: Option<u32>,
    model: Arc<str>,
    clock: Arc<dyn Clock>,
    random: Arc<dyn Random>,
    provider: SharedEmbedding,
    cache: Option<Arc<dyn EmbeddingCache>>,
    limiter: Option<Arc<Semaphore>>,
}

impl EmbeddingModel {
    /// Configure a provider route and model.
    pub fn builder(provider: impl Into<String>, model: impl Into<String>) -> EmbeddingBuilder {
        EmbeddingBuilder::new(provider, model)
    }

    /// Embed a single text.
    pub async fn embed(&self, text: impl Into<Arc<str>>, purpose: Purpose) -> Result<Embedding, EmbeddingError> {
        self.embed_many([text.into()], purpose).await?.single()
    }

    /// Embed a collection, preserving the caller's order.
    /// Dropping the future stops outstanding requests and discards even finished batches.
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
