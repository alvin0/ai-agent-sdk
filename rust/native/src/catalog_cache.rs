use ai_agent_sdk_core::catalog_cache;
use napi_derive::napi;

#[napi]
pub struct CatalogCache {
    inner: catalog_cache::CatalogCache,
}

#[napi]
impl CatalogCache {
    #[napi(constructor)]
    pub fn new(fresh_ttl_ms: f64, stale_ttl_ms: f64, failure_retry_ms: f64, max_failure_retry_ms: f64) -> Self {
        Self {
            inner: catalog_cache::CatalogCache::new(fresh_ttl_ms, stale_ttl_ms, failure_retry_ms, max_failure_retry_ms),
        }
    }

    #[napi]
    pub fn reuse(&self, now: f64, force: bool) -> u32 {
        self.inner.reuse(now, force) as u32
    }

    #[napi]
    pub fn begin_success(&mut self, now: f64) -> f64 {
        self.inner.begin_success(now)
    }

    #[napi]
    pub fn commit_success(&mut self, permanent: bool, expires: f64) {
        self.inner.commit_success(permanent, expires);
    }

    #[napi]
    pub fn begin_failure(&mut self, now: f64) -> f64 {
        self.inner.begin_failure(now)
    }

    #[napi]
    pub fn can_serve_stale(&self, now: f64) -> bool {
        self.inner.can_serve_stale(now)
    }

    #[napi]
    pub fn next_revision(&mut self) -> f64 {
        self.inner.next_revision()
    }
}
