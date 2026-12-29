use super::{
    EmbeddingCache, EmbeddingError, EmbeddingModel, EmbeddingProvider, Limits, RetryPolicy, Settings, Truncation,
};
use std::sync::Arc;
use tokio::sync::Semaphore;

/// Configuration captured once when opening an embedding model.
pub struct EmbeddingBuilder {
    settings: Settings,
    dimensions: Option<u32>,
    clock: Arc<dyn crate::Clock>,
    random: Arc<dyn crate::Random>,
    cache: Option<Arc<dyn EmbeddingCache>>,
    limiter: Option<Arc<Semaphore>>,
}

impl EmbeddingBuilder {
    /// Configure a single provider and model.
    pub fn new(provider: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            settings: Settings::new(provider, model),
            dimensions: None,
            clock: Arc::new(super::ports::Elapsed(tokio::time::Instant::now())),
            random: Arc::new(super::ports::Entropy),
            cache: None,
            limiter: None,
        }
    }

    /// Require the provider to return this width.
    pub fn dimensions(mut self, width: u32) -> Self {
        self.dimensions = Some(width);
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
        self.settings.limits = limits.into();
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

    /// Use the caller's monotonic clock to measure waits.
    pub fn clock(mut self, clock: impl crate::Clock + 'static) -> Self {
        self.clock = Arc::new(clock);
        self
    }

    /// Use caller-supplied entropy for jitter.
    pub fn random(mut self, random: impl crate::Random + 'static) -> Self {
        self.random = Arc::new(random);
        self
    }

    /// Apply the provider's batch limits beneath explicit overrides.
    pub fn catalog_limits(mut self, limits: Limits) -> Self {
        self.settings.catalog = limits.into();
        self
    }

    /// Declare the provider's input token ceiling.
    pub fn max_input_tokens(mut self, tokens: u32) -> Self {
        self.settings.max_input_tokens = Some(f64::from(tokens));
        self
    }

    /// Declare selectable widths.
    pub fn supported_dimensions(mut self, widths: impl IntoIterator<Item = u32>) -> Self {
        self.settings.supported_dimensions = Some(widths.into_iter().map(f64::from).collect());
        self
    }

    /// Specify the model revision used in scoped cache keys.
    pub fn revision(mut self, revision: impl Into<String>) -> Self {
        self.settings.profile.model_revision = Some(revision.into());
        self
    }

    /// Declare an identity shared by compatible models.
    pub fn compatibility_identity(mut self, identity: impl Into<String>) -> Self {
        self.settings.profile.compatibility_identity = identity.into();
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
            model: Arc::from(self.settings.model.as_str()),
            dimensions: self.dimensions,
            clock: self.clock,
            random: self.random,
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
