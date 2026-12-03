//! Bounded managed-lead synthesis after outstanding work and reports settle.

/// Tracks unsuccessful synthesis wakes and resets them after new information.
#[derive(Debug)]
pub struct TeamSynthesisGuard {
    revision: f64,
    limit: f64,
    wakes: f64,
}

impl TeamSynthesisGuard {
    #[must_use]
    pub fn new(revision: f64, limit: f64) -> Self {
        Self {
            revision,
            limit,
            wakes: 0.0,
        }
    }

    /// Snapshot report delivery and outstanding work after joining host tasks.
    pub fn observe(&mut self, revision: f64, outstanding: f64) {
        if outstanding > 0.0 || revision != self.revision {
            self.wakes = 0.0;
        }
        self.revision = revision;
    }

    /// Reserve the wake before invoking the host's synchronous scheduler.
    pub fn wake(&mut self) {
        self.wakes += 1.0;
    }

    #[must_use]
    pub fn used(&self) -> f64 {
        self.wakes
    }

    #[must_use]
    pub fn exhausted(&self) -> bool {
        self.wakes >= self.limit
    }
}

#[cfg(test)]
mod tests {
    use super::TeamSynthesisGuard;

    #[test]
    fn keeps_the_retry_count_when_no_worker_progress_arrived() {
        let mut guard = TeamSynthesisGuard::new(6.0, 2.0);
        guard.wake();
        guard.observe(6.0, 0.0);
        assert_eq!(guard.used(), 1.0);
        assert!(!guard.exhausted());
        guard.wake();
        assert!(guard.exhausted());
    }

    #[test]
    fn resets_when_new_reports_or_outstanding_work_are_observed() {
        let mut guard = TeamSynthesisGuard::new(6.0, 1.0);
        guard.wake();
        guard.observe(7.0, 0.0);
        assert_eq!(guard.used(), 0.0);
        guard.wake();
        guard.observe(7.0, 1.0);
        assert!(!guard.exhausted());
    }
}
