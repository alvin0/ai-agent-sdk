use std::cmp::Ordering;

const PRESSURE_BACKOFF_STEPS: f64 = 4.0;
const PRESSURE_FAILURE_STEPS: f64 = 2.0;

/// State shared by automatic pressure maintenance and provider overflow recovery.
#[derive(Debug)]
pub struct CompactionState {
    overflow_turn: f64,
    overflow_retries: f64,
    recovering_overflow: bool,
    pressure_cooldown: f64,
}

impl Default for CompactionState {
    fn default() -> Self {
        Self {
            overflow_turn: -1.0,
            overflow_retries: 0.0,
            recovering_overflow: false,
            pressure_cooldown: 0.0,
        }
    }
}

impl CompactionState {
    pub fn state(&self) -> [f64; 4] {
        [
            self.overflow_turn,
            self.overflow_retries,
            f64::from(u8::from(self.recovering_overflow)),
            self.pressure_cooldown,
        ]
    }

    pub fn restore_state(&mut self, state: [f64; 4]) {
        let [turn, retries, recovering, cooldown] = state;
        self.overflow_turn = turn;
        self.overflow_retries = retries;
        self.recovering_overflow = recovering > 0.0;
        self.pressure_cooldown = cooldown;
    }

    pub fn consume_pressure_cooldown(&mut self) -> bool {
        if self.pressure_cooldown > 0.0 {
            self.pressure_cooldown -= 1.0;
            return true;
        }
        false
    }

    pub fn begin_pressure(&mut self) {
        if !self.recovering_overflow {
            self.overflow_retries = 0.0;
        }
        self.recovering_overflow = false;
    }

    pub fn set_pressure_backoff(&mut self, steps: f64) {
        self.pressure_cooldown = steps;
    }

    pub fn finish_pressure(&mut self, estimated: f64, threshold: f64) {
        if estimated >= threshold && self.pressure_cooldown < PRESSURE_BACKOFF_STEPS {
            self.pressure_cooldown = PRESSURE_BACKOFF_STEPS;
        }
    }

    pub fn fail_pressure(&mut self) {
        self.pressure_cooldown = PRESSURE_FAILURE_STEPS;
    }

    pub fn is_overflow_turn(&self, turn: f64) -> bool {
        self.overflow_turn.partial_cmp(&turn) == Some(Ordering::Equal)
    }

    pub fn reset_overflow_turn(&mut self, turn: f64) {
        self.overflow_turn = turn;
        self.overflow_retries = 0.0;
    }

    pub fn allow_overflow(&self, limit: f64) -> bool {
        // An unordered comparison admits a retry, like the JS >= guard.
        !matches!(
            self.overflow_retries.partial_cmp(&limit),
            Some(Ordering::Equal | Ordering::Greater)
        )
    }

    pub fn complete_overflow(&mut self) {
        // Completion applies to the shared state at the time the awaited host
        // operation returns. Other hooks may have selected a turn in the interim.
        self.overflow_retries += 1.0;
        self.recovering_overflow = true;
    }
}

/// Classify a completed pressure attempt using the same numeric comparisons as
/// the SDK. The host has already established that a threshold is configured.
#[must_use]
pub fn compaction_pressure_backoff(threshold: f64, before: f64, after: f64, non_compactable: f64) -> u32 {
    if after < threshold {
        return 0;
    }
    if non_compactable >= threshold {
        return 1;
    }
    let relative_minimum = (before * 0.01).ceil();
    if relative_minimum.is_nan() {
        return 0;
    }
    if before - after < relative_minimum.max(256.0) {
        2
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::compaction_pressure_backoff;

    #[test]
    fn preserves_pressure_precedence_and_javascript_unordered_comparisons() {
        assert_eq!(compaction_pressure_backoff(1000.0, 1350.0, 900.0, 1000.0), 0);
        assert_eq!(compaction_pressure_backoff(1000.0, 1350.0, 1200.0, 1000.0), 1);
        assert_eq!(compaction_pressure_backoff(1000.0, 1350.0, 1200.0, 400.0), 2);
        assert_eq!(compaction_pressure_backoff(1000.0, 1456.0, 1200.0, 400.0), 0);
        assert_eq!(compaction_pressure_backoff(1000.0, 100_000.1, 99_000.0, 400.0), 2);
        assert_eq!(compaction_pressure_backoff(f64::NAN, 1300.0, 1200.0, 400.0), 2);
        assert_eq!(compaction_pressure_backoff(f64::NAN, f64::NAN, 1200.0, 400.0), 0);
        assert_eq!(compaction_pressure_backoff(0.0, 0.0, f64::NAN, 0.0), 1);
    }
}
