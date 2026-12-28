//! Team delivery, collaboration, and managed worker policies.

mod collaboration;
mod managed_team;
mod settlement;
mod synthesis;
mod team_policy;
mod wait_graph;
mod worker_policy;

pub use collaboration::{InvalidTaskGraph, check_task_graph, task_edit};
pub use managed_team::{
    InvalidManagedTeamState, ManagedBatchState, ManagedSpawnOrder, dependencies_ready, dependent_release_plan,
};
pub use settlement::{
    ScalarTeamResultClaims, TeamProgressRetry, TeamReceiptLedger, TeamResultClaims, decode_team_claim_address,
    managed_settlement_budget, team_progress_delay,
};
pub use synthesis::TeamSynthesisGuard;
pub use team_policy::{TeamWakeState, team_progress_decision, team_progress_report_action, team_progress_stop_blocks};
pub use wait_graph::WaitGraph;
pub use worker_policy::{
    InvalidWriteScopes, WriteScopeError, conflicting_write_scopes, managed_worker_state, normalize_write_scope,
};

use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MailboxLimit {
    Messages,
    Bytes,
}

impl MailboxLimit {
    #[must_use]
    pub fn code(self) -> f64 {
        match self {
            Self::Messages => -1.0,
            Self::Bytes => -2.0,
        }
    }
}

/// Bounds an audit mailbox while the host delivers messages and retains records.
///
/// The host supplies positive safe integer limits and serialized byte counts.
/// It applies the returned eviction count to the corresponding oldest records.
#[derive(Debug)]
pub struct MailboxBudget {
    max_messages: f64,
    max_bytes: f64,
    retained_sizes: Option<VecDeque<f64>>,
    retained_messages: f64,
    retained_bytes: f64,
    pending_messages: f64,
    pending_bytes: f64,
}

impl MailboxBudget {
    pub(crate) fn limit(&self, error: MailboxLimit) -> f64 {
        match error {
            MailboxLimit::Bytes => self.max_bytes,
            MailboxLimit::Messages => self.max_messages,
        }
    }

    #[must_use]
    pub fn new(max_messages: f64, max_bytes: f64, evict_oldest: bool) -> Self {
        Self {
            max_messages,
            max_bytes,
            retained_sizes: evict_oldest.then(VecDeque::new),
            retained_messages: 0.0,
            retained_bytes: 0.0,
            pending_messages: 0.0,
            pending_bytes: 0.0,
        }
    }

    /// Reserve space before invoking the destination, including its potential reply.
    ///
    /// A reservation that cannot fit even an empty log must preserve existing records.
    pub fn reserve(&mut self, bytes: f64) -> Result<f64, MailboxLimit> {
        let evicted = if self.retained_sizes.is_some()
            && self.pending_messages < self.max_messages
            && self.pending_bytes + bytes <= self.max_bytes
        {
            self.evict_for(bytes)
        } else {
            0.0
        };
        if let Some(limit) = self.exceeded_limit(bytes) {
            return Err(limit);
        }
        self.pending_messages += 1.0;
        self.pending_bytes += bytes;
        Ok(evicted)
    }

    /// Release one successful reservation with its original byte count.
    pub fn release(&mut self, bytes: f64) {
        if self.pending_messages == 0.0 {
            return;
        }
        self.pending_messages -= 1.0;
        self.pending_bytes -= bytes;
    }

    /// Record the actual delivered size while the reservation remains held.
    pub fn accept(&mut self, bytes: f64) {
        if let Some(sizes) = self.retained_sizes.as_mut() {
            sizes.push_back(bytes);
        }
        self.retained_messages += 1.0;
        self.retained_bytes += bytes;
    }

    /// Discard retained records and keep outstanding reservations available to release.
    pub fn clear(&mut self) {
        if let Some(sizes) = self.retained_sizes.as_mut() {
            *sizes = VecDeque::new();
        }
        self.retained_messages = 0.0;
        self.retained_bytes = 0.0;
    }

    /// Check sequential acceptances without copying or evicting any retained records.
    pub(crate) fn check_acceptances(&self, sizes: impl IntoIterator<Item = f64>) -> Result<(), MailboxLimit> {
        let may_evict = self.retained_sizes.is_some();
        let mut messages = self.pending_messages + if may_evict { 0.0 } else { self.retained_messages };
        let mut bytes = self.pending_bytes + if may_evict { 0.0 } else { self.retained_bytes };
        for size in sizes {
            if messages >= self.max_messages {
                return Err(MailboxLimit::Messages);
            }
            if bytes + size > self.max_bytes {
                return Err(MailboxLimit::Bytes);
            }
            if !may_evict {
                messages += 1.0;
                bytes += size;
            }
        }
        Ok(())
    }

    fn exceeded_limit(&self, bytes: f64) -> Option<MailboxLimit> {
        if self.retained_messages + self.pending_messages >= self.max_messages {
            Some(MailboxLimit::Messages)
        } else if self.retained_bytes + self.pending_bytes + bytes > self.max_bytes {
            Some(MailboxLimit::Bytes)
        } else {
            None
        }
    }

    fn evict_for(&mut self, bytes: f64) -> f64 {
        let mut evicted = 0.0;
        while self.exceeded_limit(bytes).is_some() {
            let Some(removed) = self.retained_sizes.as_mut().and_then(VecDeque::pop_front) else {
                break;
            };
            self.retained_messages -= 1.0;
            self.retained_bytes -= removed;
            evicted += 1.0;
        }
        evicted
    }
}

#[cfg(test)]
mod tests {
    use super::{MailboxBudget, MailboxLimit};

    #[test]
    fn prioritizes_message_limit_and_releases_failed_delivery() {
        let mut budget = MailboxBudget::new(1.0, 10.0, false);
        assert_eq!(budget.reserve(10.0), Ok(0.0));
        assert_eq!(budget.reserve(11.0), Err(MailboxLimit::Messages));
        budget.release(10.0);
        assert_eq!(budget.reserve(11.0), Err(MailboxLimit::Bytes));
        assert_eq!(budget.reserve(10.0), Ok(0.0));
    }

    #[test]
    fn evicts_multiple_oldest_records_and_keeps_actual_reply_size() {
        let mut budget = MailboxBudget::new(4.0, 10.0, true);
        for bytes in [2.0, 3.0, 4.0] {
            assert_eq!(budget.reserve(bytes), Ok(0.0));
            budget.accept(bytes);
            budget.release(bytes);
        }
        assert_eq!(budget.reserve(6.0), Ok(2.0));
        budget.accept(3.0);
        budget.release(6.0);
        assert_eq!(budget.reserve(3.0), Ok(0.0));
    }

    #[test]
    fn checking_a_spawn_batch_leaves_retained_entries_in_place() {
        let mut reject = MailboxBudget::new(2.0, 12.0, false);
        reject.accept(6.0);
        assert_eq!(reject.check_acceptances([4.0, 1.0]), Err(MailboxLimit::Messages));
        assert_eq!(reject.reserve(7.0), Err(MailboxLimit::Bytes));
        assert_eq!(reject.reserve(6.0), Ok(0.0));

        let mut evict = MailboxBudget::new(2.0, 12.0, true);
        evict.accept(6.0);
        assert_eq!(evict.check_acceptances([12.0, 13.0]), Err(MailboxLimit::Bytes));
        assert_eq!(evict.reserve(1.0), Ok(0.0));
    }

    #[test]
    fn rejects_oversized_requests_without_draining_history() {
        let mut budget = MailboxBudget::new(4.0, 10.0, true);
        budget.accept(9.0);
        assert_eq!(budget.reserve(11.0), Err(MailboxLimit::Bytes));
        assert_eq!(budget.reserve(2.0), Ok(1.0));
    }

    #[test]
    fn clearing_retention_preserves_outstanding_reservations() {
        let mut budget = MailboxBudget::new(2.0, 10.0, true);
        budget.accept(1.0);
        assert_eq!(budget.reserve(8.0), Ok(0.0));
        budget.clear();
        assert_eq!(budget.reserve(2.0), Ok(0.0));
        budget.release(2.0);
        budget.release(8.0);
        assert_eq!(budget.reserve(10.0), Ok(0.0));
    }

    #[test]
    fn supports_limits_above_wasm32_integer_range() {
        let large = f64::from(u32::MAX) + 1.0;
        let mut budget = MailboxBudget::new(large, large, false);
        assert_eq!(budget.reserve(large), Ok(0.0));
        assert_eq!(budget.reserve(1.0), Err(MailboxLimit::Bytes));
    }
}
