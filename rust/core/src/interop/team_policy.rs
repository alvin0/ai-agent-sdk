//! Local Team wake watermarks and managed progress decisions.

#[derive(Debug, Default)]
pub struct TeamWakeState {
    requested: f64,
    consumed: f64,
}

impl TeamWakeState {
    /// Coalesce requests into the newest watermark, even while a task is running.
    pub fn request(&mut self, sequence: f64, has_task: bool) -> bool {
        self.requested = if self.requested.is_nan() || sequence.is_nan() {
            f64::NAN
        } else {
            self.requested.max(sequence)
        };
        !has_task
    }

    #[must_use]
    pub fn requested(&self) -> f64 {
        self.requested
    }

    #[must_use]
    pub fn pending(&self) -> bool {
        self.consumed < self.requested
    }

    /// After observers settle, schedule again only for work beyond the delivered watermark.
    pub(crate) fn after_delivery(&self) -> Option<f64> {
        self.pending().then_some(self.requested)
    }

    /// Complete the observed watermark without consuming requests that landed later.
    pub fn consume(&mut self, through: f64) {
        self.consumed = through;
    }

    /// Cancel all requests currently queued. The host carries the active loop's
    /// cancellation publication bit because that promise can unwind separately.
    pub fn cancel_remaining(&mut self, already_reported: bool) -> bool {
        self.consume(self.requested);
        !already_reported
    }

    #[must_use]
    pub fn confirm_idle(&self, observed: f64) -> bool {
        self.consumed >= self.requested && observed == self.requested
    }
}

/// A configure or expiry check reads host facts lazily to preserve short-circuit
/// order across caller-owned session accessors and clock samples.
pub fn team_progress_decision<E>(phase: u32, mut read: impl FnMut(u32) -> Result<bool, E>) -> Result<u32, E> {
    let facts = match phase {
        0 => 3, // configure: delivering, stop requested, blocked
        1 => 4, // expiry: team closed, owner aborted, lead ended, time exhausted
        2 => 2, // settlement: worker busy, follow-up waves still possible
        _ => 0,
    };
    for fact in 0..facts {
        if read(fact)? {
            return Ok(fact + 1);
        }
    }
    Ok(0)
}

/// Select between skipping an idle interval, stopping a stalled report or delivering it.
#[must_use]
pub fn team_progress_report_action(busy: bool, elapsed: f64, stall_threshold: f64) -> u32 {
    if elapsed >= stall_threshold {
        1
    } else if busy {
        2
    } else {
        0
    }
}

/// Whether a stop blocks callers from configuring progress again within the invocation.
#[must_use]
pub fn team_progress_stop_blocks(reason: &str) -> bool {
    matches!(
        reason,
        "host" | "delivery-failed" | "aborted" | "steered" | "max-duration" | "max-reports" | "closed"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesces_and_preserves_work_newer_than_successful_or_covered_watermark() {
        let mut wake = TeamWakeState::default();
        assert!(wake.confirm_idle(0.0));
        assert!(wake.request(4.0, false));
        assert!(!wake.request(8.0, true));
        assert!(!wake.request(5.0, true));
        assert_eq!(wake.requested(), 8.0);
        assert!(wake.pending());
        wake.request(9.0, true);
        wake.consume(8.0);
        assert!(wake.pending());
        assert!(!wake.confirm_idle(8.0));
        wake.consume(9.0);
        assert!(wake.confirm_idle(9.0));
    }

    #[test]
    fn consumes_late_queued_requests_at_cancellation_without_repeating_publication() {
        let mut wake = TeamWakeState::default();
        wake.request(1.0, false);
        wake.request(2.0, true);
        assert!(wake.cancel_remaining(false));
        assert!(wake.confirm_idle(2.0));
        wake.request(3.0, true);
        assert!(!wake.cancel_remaining(true));
        assert!(wake.confirm_idle(3.0));
        assert!(wake.request(4.0, false));
        assert!(wake.pending());
    }

    #[test]
    fn progress_policy_preserves_precedence_and_stops_reading_early() {
        let mut reads = vec![];
        let expired = team_progress_decision(1, |fact| {
            reads.push(fact);
            Ok::<_, ()>(fact >= 1)
        });
        assert_eq!(expired, Ok(2));
        assert_eq!(reads, [0, 1]);
        assert_eq!(team_progress_decision(0, |_| Ok::<_, ()>(true)), Ok(1));
        assert_eq!(team_progress_report_action(false, 10.0, 10.0), 1);
        assert_eq!(team_progress_report_action(true, 9.0, 10.0), 2);
        assert!(team_progress_stop_blocks("closed"));
        assert!(!team_progress_stop_blocks("settled"));
    }
}
