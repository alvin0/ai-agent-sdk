//! Freshness and failure backoff for one provider's model catalog.
//! The host owns snapshots, the clock, and the in-flight provider request.

#[derive(Debug, Default)]
enum LastGood {
    #[default]
    Missing,
    Permanent,
    Expires(f64),
}

mod actions;

macro_rules! declare_actions {
    ($($name:ident = $tag:literal),*) => {
        /// Decisions refer to the host's existing immutable snapshots.
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        #[repr(u32)]
        pub enum CacheAction {
            $($name = $tag,)*
        }
    };
}

actions::catalog_actions!(declare_actions);

#[derive(Debug)]
pub struct CatalogCache {
    fresh_ttl: f64,
    stale_ttl: f64,
    first_delay: f64,
    maximum_delay: f64,
    next_delay: f64,
    retry_at: f64,
    revision: f64,
    good: LastGood,
}

impl CatalogCache {
    /// The host validates durations before creating a cache entry.
    #[must_use]
    pub fn new(fresh_ttl: f64, stale_ttl: f64, first_delay: f64, maximum_delay: f64) -> Self {
        Self {
            fresh_ttl,
            stale_ttl,
            first_delay,
            maximum_delay,
            next_delay: first_delay,
            retry_at: 0.0,
            revision: 0.0,
            good: LastGood::Missing,
        }
    }

    #[must_use]
    pub fn reuse(&self, now: f64, force: bool) -> CacheAction {
        match self.good {
            LastGood::Permanent => CacheAction::Good,
            LastGood::Expires(expires) if !force && now < expires => CacheAction::Good,
            _ if !force && now < self.retry_at => CacheAction::Latest,
            _ => CacheAction::Refresh,
        }
    }

    /// Reset failure backoff before the host formats the snapshot. An invalid
    /// clock can throw during formatting. In that case the last good snapshot
    /// and its expiry remain usable.
    pub fn begin_success(&mut self, now: f64) -> f64 {
        self.next_delay = self.first_delay;
        self.retry_at = 0.0;
        now + self.fresh_ttl
    }

    pub fn commit_success(&mut self, permanent: bool, expires: f64) {
        self.good = if permanent {
            LastGood::Permanent
        } else {
            LastGood::Expires(expires)
        };
    }

    pub fn begin_failure(&mut self, now: f64) -> f64 {
        let delay = self.next_delay.min(self.maximum_delay);
        self.retry_at = now + delay;
        self.next_delay = (delay * 2.0).min(self.maximum_delay);
        self.retry_at
    }

    #[must_use]
    pub fn can_serve_stale(&self, now: f64) -> bool {
        match self.good {
            LastGood::Missing => false,
            LastGood::Permanent => true,
            LastGood::Expires(expires) => now <= expires + self.stale_ttl,
        }
    }

    /// The host consumes the revision as it constructs a snapshot, even if a
    /// later operation in that same construction fails.
    pub fn next_revision(&mut self) -> f64 {
        self.revision += 1.0;
        self.revision
    }
}

#[cfg(test)]
mod tests {
    use super::{CacheAction, CatalogCache};

    #[test]
    fn fresh_beats_backoff_and_expiry_uses_distinct_boundaries() {
        let mut entry = CatalogCache::new(10.0, 6.0, 3.0, 10.0);
        assert_eq!(entry.reuse(0.0, false), CacheAction::Refresh);
        let expires = entry.begin_success(0.0);
        entry.commit_success(false, expires);
        assert_eq!(entry.begin_failure(9.0), 12.0);
        assert_eq!(entry.reuse(9.0, false), CacheAction::Good);
        assert_eq!(entry.reuse(10.0, false), CacheAction::Latest);
        assert_eq!(entry.reuse(10.0, true), CacheAction::Refresh);
        assert_eq!(entry.reuse(12.0, false), CacheAction::Refresh);
        assert!(entry.can_serve_stale(16.0));
        assert!(!entry.can_serve_stale(17.0));
    }

    #[test]
    fn failed_construction_can_consume_revision_without_replacing_last_good() {
        let mut entry = CatalogCache::new(5.0, 0.0, 3.0, 10.0);
        assert_eq!(entry.next_revision(), 1.0);
        entry.commit_success(false, 55.0);
        assert_eq!(entry.begin_failure(0.0), 3.0);
        assert_eq!(entry.begin_failure(3.0), 9.0);
        assert_eq!(entry.begin_failure(9.0), 19.0);
        assert!(entry.begin_success(f64::NAN).is_nan());
        assert_eq!(entry.next_revision(), 2.0);
        assert_eq!(entry.begin_failure(0.0), 3.0);
        assert_eq!(entry.reuse(50.0, false), CacheAction::Good);
        entry.commit_success(true, f64::NAN);
        assert_eq!(entry.reuse(f64::NAN, true), CacheAction::Good);
    }
}
