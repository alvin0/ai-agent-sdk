//! Scheduling state for a host-owned embedding iterator and worker promises.

use std::{error::Error, fmt};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidEmbeddingPhase(pub u8);

impl fmt::Display for InvalidEmbeddingPhase {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "invalid embedding limiter phase {}", self.0)
    }
}

impl Error for InvalidEmbeddingPhase {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum EmbeddingFinish {
    Exhausted = 0,
    Aborted = 1,
    Failed = 2,
}

#[derive(Debug, Default)]
pub struct EmbeddingLimiter {
    started: f64,
    aborted: bool,
    exhausted: bool,
    failed: bool,
}

impl EmbeddingLimiter {
    /// Whether the next host action may proceed. The host reads a signal or
    /// iterator result only after reaching its observation phase.
    pub fn step(&mut self, phase: u8, observed: bool) -> Result<bool, InvalidEmbeddingPhase> {
        match phase {
            0 => Ok(!self.failed && !self.exhausted),
            1 => Ok(self.observe_abort(observed)),
            // A locked pull is skipped. Its owning worker records cancellation
            // after it resumes and checks again outside the pull lock.
            2 => Ok(!observed),
            3 => Ok(self.observe_abort(observed) && !self.failed),
            4 => {
                self.exhausted |= observed;
                Ok(!observed)
            }
            5 => Ok(!self.failed),
            6 => Ok(!std::mem::replace(&mut self.failed, true)),
            _ => Err(InvalidEmbeddingPhase(phase)),
        }
    }

    fn observe_abort(&mut self, aborted: bool) -> bool {
        self.aborted |= aborted;
        !aborted
    }

    /// Returns the granted zero-based ordinal, or -1 on cancellation.
    pub fn dispatch(&mut self, aborted: bool) -> f64 {
        if !self.observe_abort(aborted) {
            return -1.0;
        }
        let ordinal = self.started;
        self.started += 1.0;
        ordinal
    }

    pub fn started(&self) -> f64 {
        self.started
    }

    pub fn finish(&self) -> EmbeddingFinish {
        if self.failed {
            EmbeddingFinish::Failed
        } else if self.aborted || !self.exhausted {
            EmbeddingFinish::Aborted
        } else {
            EmbeddingFinish::Exhausted
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{EmbeddingFinish, EmbeddingLimiter, InvalidEmbeddingPhase};

    #[test]
    fn failure_is_latched_once_and_beats_cancellation() -> Result<(), InvalidEmbeddingPhase> {
        let mut limiter = EmbeddingLimiter::default();
        assert_eq!(limiter.dispatch(false), 0.0);
        assert!(limiter.step(6, false)?);
        assert!(!limiter.step(3, true)?);
        assert!(limiter.aborted);
        assert!(!limiter.step(6, false)?);
        assert!(!limiter.step(0, false)?);
        assert!(!limiter.step(5, false)?);
        assert_eq!(limiter.finish(), EmbeddingFinish::Failed);
        assert_eq!(limiter.started(), 1.0);
        Ok(())
    }

    #[test]
    fn locked_abort_is_rechecked_before_latching() -> Result<(), InvalidEmbeddingPhase> {
        let mut limiter = EmbeddingLimiter::default();
        assert!(!limiter.step(2, true)?);
        assert!(!limiter.aborted);
        assert!(!limiter.step(4, true)?);
        assert!(!limiter.step(0, false)?);
        assert_eq!(limiter.finish(), EmbeddingFinish::Exhausted);
        Ok(())
    }

    #[test]
    fn cancelled_dispatch_does_not_consume_an_ordinal() -> Result<(), InvalidEmbeddingPhase> {
        let mut limiter = EmbeddingLimiter::default();
        assert_eq!(limiter.dispatch(false), 0.0);
        assert_eq!(limiter.dispatch(true), -1.0);
        assert_eq!(limiter.dispatch(false), 1.0);
        assert!(!limiter.step(4, true)?);
        assert_eq!(limiter.started(), 2.0);
        assert_eq!(limiter.finish(), EmbeddingFinish::Aborted);
        assert_eq!(limiter.step(7, false), Err(InvalidEmbeddingPhase(7)));
        Ok(())
    }
}
