//! Provider-attempt reservation and usage attribution.

/// The ordinal sequence belongs to one model call. The host supplies a view of
/// its open attempts and keeps their spans, payloads and callbacks.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct ModelAttemptSequence {
    next_attempt: f64,
}

impl Default for ModelAttemptSequence {
    fn default() -> Self {
        Self { next_attempt: 1.0 }
    }
}

impl ModelAttemptSequence {
    /// Reserves an ordinal before audit or any other host work can suspend.
    pub fn reserve(&mut self) -> f64 {
        let attempt = self.next_attempt;
        self.next_attempt += 1.0;
        attempt
    }

    /// Selects the destination for untagged stream usage. Zero means the host
    /// should retain the evidence only at the model-call level.
    pub fn usage_target(&self, open_attempts: f64, sole_open_number: f64) -> f64 {
        if self.next_attempt == 1.0 || open_attempts > 1.0 {
            return 0.0;
        }
        if open_attempts == 1.0 {
            return sole_open_number;
        }
        // The provider may emit its final usage after ending its attempt. Use
        // reservation order, even if audit completion or terminal callbacks
        // were observed out of order.
        self.next_attempt - 1.0
    }
}

/// Attempt evidence completeness used by the observation report.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum AttemptCoverage {
    Missing = 0,
    Partial = 1,
    Complete = 2,
    NotApplicable = 3,
}

/// Classifies terminal evidence using facts read at the host boundary.
pub fn terminal_attempt_coverage(not_sent: bool, complete_and_final: bool, has_counters: bool) -> AttemptCoverage {
    if not_sent {
        AttemptCoverage::NotApplicable
    } else if complete_and_final {
        AttemptCoverage::Complete
    } else if has_counters {
        AttemptCoverage::Partial
    } else {
        AttemptCoverage::Missing
    }
}

/// Applies later stream evidence without turning partial terminal evidence into
/// authoritative usage. The host attaches any error and its original details.
pub fn supplemented_attempt_coverage(previous: f64, invalid: bool, has_counters: bool) -> f64 {
    if invalid || (previous == 0.0 && has_counters) {
        1.0
    } else {
        previous
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_reservation_order_when_open_and_terminal_order_differ() {
        let mut attempts = ModelAttemptSequence::default();
        assert_eq!(attempts.usage_target(0.0, 0.0), 0.0);
        assert_eq!(attempts.reserve(), 1.0);
        assert_eq!(attempts.reserve(), 2.0);
        assert_eq!(attempts.usage_target(0.0, 0.0), 2.0);
        assert_eq!(attempts.usage_target(1.0, 1.0), 1.0);
        assert_eq!(attempts.usage_target(2.0, 1.0), 0.0);
        assert_eq!(attempts.usage_target(1.0, 2.0), 2.0);
        assert_eq!(attempts.usage_target(0.0, 0.0), 2.0);
    }

    #[test]
    fn late_usage_never_promotes_missing_or_invalid_evidence_to_complete() {
        assert_eq!(
            terminal_attempt_coverage(true, true, true),
            AttemptCoverage::NotApplicable
        );
        assert_eq!(terminal_attempt_coverage(false, true, true), AttemptCoverage::Complete);
        assert_eq!(terminal_attempt_coverage(false, false, true), AttemptCoverage::Partial);
        assert_eq!(terminal_attempt_coverage(false, false, false), AttemptCoverage::Missing);
        assert_eq!(supplemented_attempt_coverage(0.0, false, true), 1.0);
        assert_eq!(supplemented_attempt_coverage(2.0, true, true), 1.0);
        assert_eq!(supplemented_attempt_coverage(1.0, false, true), 1.0);
        assert_eq!(supplemented_attempt_coverage(3.0, false, true), 3.0);
    }
}
