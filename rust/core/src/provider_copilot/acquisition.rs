//! A cached token is usable only after authenticating the currently selected grant.
use std::future::Future;

/// Storage and cache of a single Copilot token operation. Methods run in order.
pub trait Acquisition: Sized {
    /// Current grant and revision. A missing record must be checked before cache access.
    type Record;
    /// Validated grant and its cache key.
    type Grant;
    /// Cache selected for this operation.
    type Cache;
    /// Resolved service token.
    type Output;
    /// Cancellation, store, validation or exchange failure.
    type Error;

    /// Read the current source.
    fn read(&mut self) -> impl Future<Output = Result<Self::Record, Self::Error>>;
    /// Validate this source and return a grant or a missing-login error.
    fn validate(&self, source: Self::Record) -> Result<Self::Grant, Self::Error>;
    /// Bind the application's cache, using the default if it supplied none.
    fn cache(&self) -> Result<Self::Cache, Self::Error>;
    /// Whether the caller explicitly requested a refresh. Defaults to false.
    fn forced(&self) -> Result<bool, Self::Error>;
    /// Discard a cached token before joining or launching an exchange.
    fn invalidate(&self, cache: &Self::Cache) -> Result<(), Self::Error>;
    /// Acquire a token bound to the given grant and revision.
    fn acquire(self, cache: Self::Cache, grant: Self::Grant)
    -> impl Future<Output = Result<Self::Output, Self::Error>>;
}

/// Validate the grant before invalidation, even for explicit refreshes.
pub async fn acquire<T: Acquisition>(mut application: T) -> Result<T::Output, T::Error> {
    let current = application.read().await?;
    let grant = application.validate(current)?;
    let cache = application.cache()?;
    if application.forced()? {
        application.invalidate(&cache)?;
    }
    application.acquire(cache, grant).await
}
