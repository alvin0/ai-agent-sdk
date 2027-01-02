//! Shared admission and accounting for a group of concurrent runs.
use crate::{
    lifecycle::{QuiescenceDecision, RuntimeLifecycle, RuntimeStatus},
    run_engine::agent::{Report, Usage},
};

/// Outcome of closing admission and waiting for live operations.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CloseReport {
    /// Provider plugin cleanup results, empty when no registrations were installed.
    pub components: Vec<super::ComponentCloseReport>,
    /// Work admitted but still running when close started.
    pub active_at_close: u64,
    /// Work that settled before the deadline.
    pub drained: u64,
    /// Work signalled for cancellation at the deadline.
    pub aborted: u64,
}

/// Total reported usage. Incomplete runs contribute only their known counters.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RuntimeUsage {
    /// Number of run reports, including failed runs with a report.
    pub runs: u64,
    /// Reports whose token totals are not authoritative.
    pub incomplete_runs: u64,
    /// Counters reported across the runs, including partial usage.
    pub tokens: Usage,
}

impl RuntimeUsage {
    /// Fold the session's terminal report once, without recounting model events.
    pub fn record(&mut self, report: &Report) {
        let usage = report.usage;
        self.runs = self.runs.saturating_add(1);
        self.incomplete_runs = self.incomplete_runs.saturating_add(u64::from(!report.authoritative));
        self.tokens.include(usage);
    }
}

/// Admission and drain decisions. The host owns timers and cancellation tokens.
#[derive(Default, Debug)]
pub struct Admission {
    gate: RuntimeLifecycle,
    active: u64,
    at_close: u64,
}

impl Admission {
    /// Check whether a new handle can be opened.
    pub const fn accepting(&self) -> bool {
        matches!(self.gate.status(), RuntimeStatus::Active)
    }

    /// Reserve a single operation before invoking any provider.
    pub fn acquire(&mut self) -> bool {
        if !self.accepting() {
            return false;
        }
        let Some(active) = self.active.checked_add(1) else {
            return false;
        };
        self.active = active;
        true
    }

    /// Release a reservation and indicate whether to wake a waiting close.
    pub fn release(&mut self) -> bool {
        self.active = self.active.saturating_sub(1);
        self.gate.quiescence_decision(false, self.active == 0) == QuiescenceDecision::Settled
    }

    /// Lock admission. Only the first caller schedules a deadline.
    pub fn begin_close(&mut self) -> bool {
        if !self.accepting() {
            return false;
        }
        self.at_close = self.active;
        self.gate.start_close();
        true
    }

    /// Claim cancellation once. Waiting is unnecessary if all leases have settled.
    pub fn finish(&mut self, expired: bool) -> Option<CloseReport> {
        if self.gate.status() != RuntimeStatus::Closing {
            return None;
        }
        if !expired && self.gate.quiescence_decision(false, self.active == 0) == QuiescenceDecision::Wait {
            return None;
        }
        self.gate.complete_quiescence();
        self.gate.finish_close();
        Some(CloseReport {
            components: Vec::new(),
            active_at_close: self.at_close,
            drained: self.at_close.saturating_sub(self.active),
            aborted: self.active,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Admission, CloseReport};

    #[test]
    fn deadline_only_aborts_the_remainder() {
        let mut gate = Admission::default();
        assert!(gate.acquire());
        assert!(gate.acquire());
        assert!(gate.begin_close());
        assert!(!gate.acquire());
        assert!(!gate.begin_close());
        assert!(!gate.release());
        assert_eq!(gate.finish(false), None);
        assert_eq!(
            gate.finish(true),
            Some(CloseReport {
                components: Vec::new(),
                active_at_close: 2,
                drained: 1,
                aborted: 1
            })
        );
        assert!(!gate.release());
        assert_eq!(gate.finish(true), None);
    }
}
