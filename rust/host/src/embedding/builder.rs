use super::{
    EmbeddingCache, EmbeddingError, EmbeddingModel, EmbeddingProvider, Limits, RetryPolicy, Settings, Truncation,
};
use std::sync::Arc;
use tokio::sync::Semaphore;

/// Configuration captured once when opening an embedding model.
pub struct EmbeddingBuilder {
    settings: Settings,
    cache: Option<Arc<dyn EmbeddingCache>>,
    limiter: Option<Arc<Semaphore>>,
}

impl EmbeddingBuilder {
    /// Start with a fully specified model generation.
    pub fn new(settings: Settings) -> Self {
        Self {
            settings,
            cache: None,
            limiter: None,
        }
    }

    /// Require the provider to return this width.
    pub fn dimensions(mut self, width: u32) -> Self {
        self.settings.dimensions = Some(f64::from(width));
        self
    }

    /// Set the maximum active batches per call.
    pub fn concurrency(mut self, limit: u32) -> Self {
        self.settings.concurrency = limit;
        self
    }

    /// Override the model's declared batch limits.
    pub fn limits(mut self, limits: Limits) -> Self {
        self.settings.limits = limits;
        self
    }

    /// Select the provider truncation policy.
    pub fn truncation(mut self, truncation: Truncation) -> Self {
        self.settings.truncation = truncation;
        self
    }

    /// Override the SDK retry policy.
    pub fn retry(mut self, policy: RetryPolicy) -> Self {
        self.settings.retry = policy;
        self
    }

    /// Enable scoped caching.
    pub fn cache(mut self, scope: impl Into<String>, cache: Arc<dyn EmbeddingCache>) -> Self {
        self.settings.cache_scope = Some(scope.into());
        self.cache = Some(cache);
        self
    }

    /// Share a limit on actual sends, including retries, with other handles.
    pub fn limiter(mut self, semaphore: Arc<Semaphore>) -> Self {
        self.limiter = Some(semaphore);
        self
    }

    /// Bind one provider and capture all fixed options.
    pub fn open(mut self, provider: impl EmbeddingProvider) -> Result<EmbeddingModel, EmbeddingError> {
        self.settings.validate()?;
        if self.cache.is_some() != self.settings.cache_scope.is_some() {
            return Err(EmbeddingError::Configuration("a cache scope requires a store".into()));
        }
        self.settings.resolve_profile();
        let provider = Arc::new(provider);
        Ok(EmbeddingModel {
            settings: Arc::new(self.settings),
            dispatch: Arc::new(move |batch| {
                let provider = provider.clone();
                Box::pin(async move { provider.embed_batch(batch).await })
            }),
            cache: self.cache,
            limiter: self.limiter,
        })
    }
}
