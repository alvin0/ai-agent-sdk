//! HTTP catalog policy. One leader publishes to all followers. A cancelled
//! leader publishes no answer and the surviving callers elect another one.
use crate::composition::registry::catalog::CatalogLimits;
use std::{future::Future, time::Duration};

pub(super) const FRESH_MS: u32 = 300_000;
pub(super) const STALE_MS: u32 = 0;
pub(super) const BACKOFF_MS: u32 = 5_000;

/// Cache settings for a single configured HTTP provider.
#[derive(Clone, Copy)]
pub struct CatalogPolicy {
    /// Use a successful answer without contacting the provider for five minutes by default.
    pub ttl: Duration,
    /// Additional time a previous answer may be served after failure. Zero by default.
    pub stale_ttl: Duration,
    /// Interval before retrying failed discovery. Five seconds by default.
    pub failure_backoff: Duration,
    /// By default retain at most 2,048 models and 4 MiB per snapshot.
    pub limits: CatalogLimits,
}

impl Default for CatalogPolicy {
    fn default() -> Self {
        Self {
            ttl: Duration::from_millis(u64::from(FRESH_MS)),
            stale_ttl: Duration::from_millis(u64::from(STALE_MS)),
            failure_backoff: Duration::from_millis(u64::from(BACKOFF_MS)),
            limits: CatalogLimits::default(),
        }
    }
}

pub(super) struct Timing {
    pub(super) ttl: f64,
    pub(super) stale: f64,
    pub(super) backoff: f64,
}

impl From<CatalogPolicy> for Timing {
    fn from(value: CatalogPolicy) -> Self {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        Self {
            ttl: ms(value.ttl),
            stale: ms(value.stale_ttl),
            backoff: ms(value.failure_backoff),
        }
    }
}

#[derive(Default)]
pub(super) struct History {
    pub(super) fetched: Option<f64>,
    pub(super) failed: Option<f64>,
}

pub(super) enum Route {
    Cached,
    Empty,
    Follow,
    Lead,
}

impl History {
    pub(super) fn admit(&self, timing: &Timing, now: f64, inflight: bool) -> Route {
        if self.fetched.is_some_and(|at| now - at < timing.ttl) {
            Route::Cached
        } else if self.failed.is_some_and(|at| now - at < timing.backoff) {
            self.after_failure(timing, now)
        } else if inflight {
            Route::Follow
        } else {
            Route::Lead
        }
    }

    fn after_failure(&self, timing: &Timing, now: f64) -> Route {
        if self.fetched.is_some_and(|at| now - at < timing.ttl + timing.stale) {
            Route::Cached
        } else {
            Route::Empty
        }
    }
}

pub(super) enum Settlement<T> {
    Replace(T),
    Failure { use_previous: bool },
    Cancelled,
}

impl History {
    pub(super) fn settle<T>(&mut self, timing: &Timing, now: f64, result: Publication<T>) -> Settlement<T> {
        match result {
            Publication::Found(rows) => {
                self.fetched = Some(now);
                self.failed = None;
                Settlement::Replace(rows)
            }
            Publication::Failed => {
                self.failed = Some(now);
                Settlement::Failure {
                    use_previous: matches!(self.after_failure(timing, now), Route::Cached),
                }
            }
            Publication::Aborted => Settlement::Cancelled,
        }
    }
}

/// What to publish after one discovery.
pub enum Publication<T> {
    /// A valid, bounded catalog.
    Found(T),
    /// Discovery failed. Apply backoff and the stale window.
    Failed,
    /// Release the lease without starting backoff.
    Aborted,
}

/// Admission result for a host with snapshots M, followers W, and writer leases L.
pub type Admission<M, W, L, E> = Result<Read<M, W, L>, E>;

/// A host owns the actual snapshots, waiters, and cancellation signal.
pub trait Port: Sized {
    /// Immutable model list.
    type Models;
    /// Subscription to another discovery.
    type Wait;
    /// Single-writer ownership.
    type Lease;
    /// Cancellation or binding failure.
    type Error;
    /// Observe or reserve the current generation before any asynchronous I/O.
    fn admit(&self) -> impl Future<Output = Admission<Self::Models, Self::Wait, Self::Lease, Self::Error>>;
    /// None means the previous leader was cancelled.
    fn follow(&self, wait: Self::Wait) -> impl Future<Output = Result<Option<Self::Models>, Self::Error>>;
    /// None represents unavailable metadata. Only cancellation rejects discovery.
    fn load(&self, lease: &Self::Lease) -> impl Future<Output = Result<Option<Self::Models>, Self::Error>>;
    /// Release all followers and return the effective result.
    fn publish(
        &self,
        lease: Self::Lease,
        result: Publication<Self::Models>,
    ) -> impl Future<Output = Result<Self::Models, Self::Error>>;
}

/// Resolve one catalog. A follower never inherits another caller's cancellation.
pub async fn resolve<P: Port>(port: P) -> Result<P::Models, P::Error> {
    loop {
        match port.admit().await? {
            Read::Ready(models) => return Ok(models),
            Read::Follow(wait) => {
                if let Some(value) = port.follow(wait).await? {
                    return Ok(value);
                }
            }
            Read::Lead(lease) => {
                let outcome = match port.load(&lease).await {
                    Ok(Some(rows)) => Publication::Found(rows),
                    Ok(None) => Publication::Failed,
                    Err(error) => {
                        port.publish(lease, Publication::Aborted).await?;
                        return Err(error);
                    }
                };
                return port.publish(lease, outcome).await;
            }
        }
    }
}

/// Cache state for hosts that can keep Rust values. One generation at a time.
/// The host must return the writer lease, including on cancellation.
pub struct Cache<T, F> {
    timing: Timing,
    history: History,
    rows: T,
    wait: Option<F>,
}

/// A read either returns immediately, borrows an existing subscription, or claims a lease.
pub enum Read<T, F, L> {
    /// Fresh, stale or empty rows.
    Ready(T),
    /// Subscribe to the current read.
    Follow(F),
    /// The caller owns the next publication.
    Lead(L),
}

impl<T: Default + Clone, F: Clone> Cache<T, F> {
    /// Create an empty cache with the given policy.
    pub fn new(policy: CatalogPolicy) -> Self {
        Self {
            timing: policy.into(),
            history: History::default(),
            rows: T::default(),
            wait: None,
        }
    }
    /// A cancelled read leaves the previous success or failure status intact.
    pub fn failed(&self) -> bool {
        self.history.failed.is_some()
    }

    /// Reserve the next generation only on a miss, under the host's cache lock.
    pub fn read<L>(&mut self, elapsed: Duration, pair: impl FnOnce() -> (L, F)) -> Read<T, F, L> {
        let now = elapsed.as_secs_f64() * 1000.0;
        match (
            self.history.admit(&self.timing, now, self.wait.is_some()),
            self.wait.as_ref(),
        ) {
            (Route::Cached, _) => Read::Ready(self.rows.clone()),
            (Route::Empty, _) => Read::Ready(T::default()),
            (Route::Follow, Some(wait)) => Read::Follow(wait.clone()),
            _ => {
                let (lease, wait) = pair();
                self.wait = Some(wait);
                Read::Lead(lease)
            }
        }
    }

    /// Publish once under the cache lock. None tells followers to try admission again.
    pub fn publish(&mut self, elapsed: Duration, result: Publication<T>) -> Option<T> {
        self.wait = None;
        let now = elapsed.as_secs_f64() * 1000.0;
        match self.history.settle(&self.timing, now, result) {
            Settlement::Replace(rows) => {
                self.rows = rows;
                Some(self.rows.clone())
            }
            Settlement::Failure { use_previous: true } => Some(self.rows.clone()),
            Settlement::Failure { use_previous: false } => Some(T::default()),
            Settlement::Cancelled => None,
        }
    }
}
