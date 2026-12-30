use super::{Gate, Runtime};
use crate::{
    EmbeddingModel, EmbeddingProvider, Error, Model, Purpose,
    core::composition::{Candidate, Failover, RegistrationError, RouteMap},
    embedding::{
        BatchResult, CallOptions, Cancellation, Embedding, EmbeddingBatch, EmbeddingError, EmbeddingMany, ProviderError,
    },
};
use std::{future::Future, pin::Pin, sync::Arc};

pub(super) struct Providers<T> {
    routes: RouteMap,
    members: Vec<T>,
}

impl<T> Default for Providers<T> {
    fn default() -> Self {
        Self {
            routes: RouteMap::default(),
            members: Vec::new(),
        }
    }
}

impl<T> Providers<T> {
    pub(super) fn register(&mut self, route: String, provider: T) -> Result<(), Error> {
        self.routes.register(route).map_err(|error| match error {
            RegistrationError::InvalidRoute => Error::config("invalid runtime provider route"),
            RegistrationError::Conflict(route) => Error::config(format!("duplicate runtime provider: {route}")),
        })?;
        self.members.push(provider);
        Ok(())
    }

    pub(super) fn resolve(&self, route: &str) -> Option<&T> {
        self.members.get(self.routes.slot(route)?)
    }
}

pub(super) struct Group {
    pub(super) policy: Option<super::FailoverPolicy>,
    pub(super) route: String,
    pub(super) candidates: Vec<(String, String)>,
}

impl Group {
    pub(super) fn resolve(
        self,
        models: &Providers<Arc<dyn Model>>,
        snapshot: Option<&super::registry::Snapshot>,
    ) -> Result<(String, Failover), Error> {
        let mut candidates = Vec::with_capacity(self.candidates.len());
        for (provider, model) in self.candidates {
            let client = models
                .resolve(&provider)
                .or_else(|| snapshot?.get(&provider))
                .cloned()
                .ok_or_else(|| Error::config(format!("unregistered failover provider: {provider}")))?;
            candidates.push(Candidate {
                provider,
                model,
                client,
            });
        }
        let started = std::time::Instant::now();
        let now = move || started.elapsed();
        let group = match self.policy {
            Some(policy) => Failover::with_policy(candidates, now, policy),
            None => Failover::new(candidates, now),
        }?;
        Ok((self.route, group))
    }
}

type Batch = Pin<Box<dyn Future<Output = Result<BatchResult, ProviderError>> + Send>>;

#[derive(Clone)]
pub(super) struct SharedEmbedding(Arc<dyn Fn(EmbeddingBatch) -> Batch + Send + Sync>);

impl SharedEmbedding {
    pub(super) fn new(provider: impl EmbeddingProvider) -> Self {
        let provider = Arc::new(provider);
        Self(Arc::new(move |batch| {
            let provider = provider.clone();
            Box::pin(async move { provider.embed_batch(batch).await })
        }))
    }
}

impl EmbeddingProvider for SharedEmbedding {
    fn embed_batch(&self, batch: EmbeddingBatch) -> impl Future<Output = Result<BatchResult, ProviderError>> + Send {
        (self.0)(batch)
    }
}

/// An embedding model sharing the runtime's admission gate and provider.
#[derive(Clone)]
pub struct RuntimeEmbedding {
    gate: Arc<Gate>,
    model: EmbeddingModel,
}

impl Runtime {
    /// Resolve an embedding route independently of the generation provider with that name.
    pub fn embedding_model(&self, route: &str, model: impl Into<String>) -> Result<RuntimeEmbedding, EmbeddingError> {
        self.inner.gate.check().map_err(|_| cancelled())?;
        let provider = self
            .inner
            .embeddings
            .resolve(route)
            .ok_or_else(|| EmbeddingError::Configuration(format!("missing embedding provider: {route}")))?;
        let model = EmbeddingModel::builder(route, model).open(provider.clone())?;
        Ok(RuntimeEmbedding {
            gate: self.inner.gate.clone(),
            model,
        })
    }
}

fn cancelled() -> EmbeddingError {
    EmbeddingError::Cancelled(Cancellation::Call)
}

impl RuntimeEmbedding {
    /// Embed one text, subject to the runtime's drain deadline.
    pub async fn embed(&self, text: impl Into<Arc<str>>, purpose: Purpose) -> Result<Embedding, EmbeddingError> {
        let result = self.embed_many([text.into()], purpose).await?;
        let values = result
            .vectors
            .into_iter()
            .next()
            .ok_or_else(|| EmbeddingError::Configuration("missing embedding".into()))?;
        Ok(Embedding {
            values,
            space: result.space,
            usage: result.usage,
            warnings: result.warnings,
        })
    }

    /// Embed a collection with one admission for all physical requests.
    pub async fn embed_many(
        &self,
        texts: impl IntoIterator<Item = impl Into<Arc<str>>>,
        purpose: Purpose,
    ) -> Result<EmbeddingMany, EmbeddingError> {
        let mut permit = self.gate.acquire().map_err(|_| cancelled())?;
        permit.start_embedding();
        let options = CallOptions {
            cancel: permit.signal(),
            ..CallOptions::default()
        };
        let result = self.model.embed_with(texts, purpose, options).await;
        permit.finish_embedding(&result);
        result
    }
}
