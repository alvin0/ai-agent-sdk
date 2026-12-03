//! Runtime admission, quiescence and lease sealing decisions.

/// Publicly observable runtime phase.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(u32)]
pub enum RuntimeStatus {
    #[default]
    Active = 0,
    Closing = 1,
    Closed = 2,
}

/// What to do after checking the active close generation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum QuiescenceDecision {
    Wait = 0,
    Settled = 1,
    CallerAbort = 2,
}

/// Whether the host should release its resources to finish shutdown.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum FinishClose {
    NotQuiesced = 0,
    Transitioned = 1,
    AlreadyClosed = 2,
}

/// Owns the runtime admission gate. The host owns the close-generation
/// snapshot, cancellation dispatch, deadline and externally visible promises.
#[derive(Debug, Default)]
pub struct RuntimeLifecycle {
    status: RuntimeStatus,
    quiesced: bool,
}

impl RuntimeLifecycle {
    pub const fn status(&self) -> RuntimeStatus {
        self.status
    }

    /// Locks admission before the host dispatches root cancellation.
    pub const fn start_close(&mut self) {
        self.status = RuntimeStatus::Closing;
    }

    /// The host calls this after root cancellation dispatch has returned.
    pub const fn quiescence_decision(&self, caller_aborted: bool, all_settled: bool) -> QuiescenceDecision {
        if !matches!(self.status, RuntimeStatus::Closing) {
            QuiescenceDecision::Wait
        } else if caller_aborted {
            QuiescenceDecision::CallerAbort
        } else if all_settled {
            QuiescenceDecision::Settled
        } else {
            QuiescenceDecision::Wait
        }
    }

    /// Confirms the host completed quiescence and sealed remaining leases.
    pub const fn complete_quiescence(&mut self) {
        self.quiesced = true;
    }

    /// Closes before calling resource cleanup so reentrant admission stays denied.
    pub const fn finish_close(&mut self) -> FinishClose {
        if matches!(self.status, RuntimeStatus::Closed) {
            FinishClose::AlreadyClosed
        } else if self.quiesced {
            self.status = RuntimeStatus::Closed;
            FinishClose::Transitioned
        } else {
            FinishClose::NotQuiesced
        }
    }
}

/// State of one host-owned lease. Sealed work may still settle after its public
/// wait has ended, but it can never publish again.
#[derive(Debug, Default)]
pub enum RuntimeLeaseState {
    #[default]
    Open,
    Sealed,
    Settled,
}

impl RuntimeLeaseState {
    pub const fn is_open(&self) -> bool {
        matches!(self, Self::Open)
    }

    pub const fn is_settled(&self) -> bool {
        matches!(self, Self::Settled)
    }

    /// Returns whether this call claimed sealing.
    pub const fn seal(&mut self) -> bool {
        if !self.is_open() {
            return false;
        }
        *self = Self::Sealed;
        true
    }

    /// Returns whether this call claimed resource release.
    pub const fn settle(&mut self) -> bool {
        if self.is_settled() {
            return false;
        }
        *self = Self::Settled;
        true
    }

    /// Claims natural completion only while deadline sealing has not won.
    pub const fn complete_if_open(&mut self) -> bool {
        if !self.is_open() {
            return false;
        }
        *self = Self::Settled;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locks_admission_until_close_and_keeps_abort_precedence() {
        let mut lifecycle = RuntimeLifecycle::default();
        assert_eq!(lifecycle.status(), RuntimeStatus::Active);
        assert_eq!(lifecycle.finish_close(), FinishClose::NotQuiesced);
        lifecycle.start_close();
        assert_eq!(lifecycle.status(), RuntimeStatus::Closing);
        assert_eq!(lifecycle.quiescence_decision(false, false), QuiescenceDecision::Wait);
        assert_eq!(lifecycle.quiescence_decision(false, true), QuiescenceDecision::Settled);
        assert_eq!(
            lifecycle.quiescence_decision(true, true),
            QuiescenceDecision::CallerAbort
        );
        lifecycle.complete_quiescence();
        assert_eq!(lifecycle.status(), RuntimeStatus::Closing);
        assert_eq!(lifecycle.finish_close(), FinishClose::Transitioned);
        assert_eq!(lifecycle.status(), RuntimeStatus::Closed);
        assert_eq!(lifecycle.finish_close(), FinishClose::AlreadyClosed);
    }

    #[test]
    fn seals_late_writes_and_allows_only_one_settlement() {
        let mut lease = RuntimeLeaseState::default();
        assert!(lease.is_open());
        assert!(lease.seal());
        assert!(!lease.is_open());
        assert!(!lease.is_settled());
        assert!(!lease.seal());
        assert!(lease.settle());
        assert!(lease.is_settled());
        assert!(!lease.settle());
        assert!(!lease.seal());
        assert!(RuntimeLeaseState::default().settle());
    }

    #[test]
    fn only_the_first_session_terminal_claim_wins() {
        let mut sealed = RuntimeLeaseState::default();
        assert!(sealed.seal());
        assert!(!sealed.complete_if_open());
        let mut completed = RuntimeLeaseState::default();
        assert!(completed.complete_if_open());
        assert!(!completed.seal());
        assert!(!completed.complete_if_open());
    }
}
