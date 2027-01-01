//! Pin the accepted generations of each target before a wait leaves the coordinator.
use super::{Generation, MemberId};
use crate::team::settlement_queue::{Report, SettlementId};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub(super) struct Frame {
    pub(super) generation: Generation,
    pub(super) order: usize,
    pub(super) report: Arc<Report>,
}

/// How a run ended for the calls that wait for its worker.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum End {
    Settled,
    /// A queued task can expire before the worker finishes an earlier task.
    Expired,
    Removed,
    /// The worker runs again for a message that came too late for this run.
    Interim,
}

pub(super) struct Receipts {
    targets: BTreeMap<MemberId, BTreeSet<Generation>>,
    accepted: Vec<(usize, Arc<Report>)>,
}

impl Receipts {
    pub(super) fn new(targets: impl IntoIterator<Item = (MemberId, BTreeSet<Generation>)>) -> Self {
        Self {
            targets: targets.into_iter().collect(),
            accepted: Vec::new(),
        }
    }

    /// Visit an accepted result, or a cancelled generation without a report.
    /// An old or future receipt cannot finish a different model activation.
    pub(super) fn accept(
        &mut self,
        member: MemberId,
        generation: Generation,
        evidence: Option<(usize, Arc<Report>)>,
    ) -> bool {
        let Some(target) = self.targets.get_mut(&member) else {
            return false;
        };
        if evidence.is_some() && target.first() != Some(&generation) {
            return false;
        }
        if !target.remove(&generation) {
            return false;
        }
        self.accepted.extend(evidence);
        true
    }

    /// A deadline retires its own pinned task, even out of order.
    pub(super) fn retire(
        &mut self,
        (member, generation): (MemberId, Generation),
        evidence: Option<(usize, Arc<Report>)>,
        end: End,
    ) -> bool {
        if end != End::Expired {
            return self.accept(member, generation, evidence);
        }
        if !self.accept(member, generation, None) {
            return false;
        }
        self.accepted.extend(evidence);
        true
    }

    /// Keep the result of a run and go on waiting for its generation.
    pub(super) fn add(
        &mut self,
        member: MemberId,
        generation: Generation,
        evidence: Option<(usize, Arc<Report>)>,
    ) -> bool {
        let waiting = self.targets.get(&member).and_then(BTreeSet::first) == Some(&generation);
        self.accepted.extend(evidence.filter(|_| waiting));
        waiting
    }

    pub(super) fn outstanding(&self) -> impl Iterator<Item = MemberId> + '_ {
        self.targets
            .iter()
            .filter_map(|(member, target)| (!target.is_empty()).then_some(*member))
    }

    pub(super) fn outstanding_for(&self, member: MemberId) -> bool {
        self.targets.get(&member).is_some_and(|target| !target.is_empty())
    }

    pub(super) fn report_count(&self) -> usize {
        self.accepted.len()
    }

    pub(super) fn contains_report(&self, id: SettlementId) -> bool {
        self.accepted.iter().any(|(_, report)| report.id == id)
    }

    pub(super) fn saved(&self) -> impl Iterator<Item = &Report> {
        self.accepted.iter().map(|(_, receipt)| receipt.as_ref())
    }

    pub(super) fn ordered_reports(mut self) -> impl Iterator<Item = (usize, Arc<Report>)> {
        self.accepted.sort_unstable_by_key(|(order, _)| *order);
        self.accepted.into_iter()
    }

    pub(super) fn reports(self) -> impl Iterator<Item = Arc<Report>> {
        self.ordered_reports().map(|(_, report)| report)
    }
}

#[cfg(test)]
mod tests {
    use super::{Generation, MemberId, Receipts, Report};
    use crate::team::settlement_queue::{SettlementId, Status};
    use std::sync::Arc;

    fn example(id: u64) -> Arc<Report> {
        Arc::new(Report {
            id: SettlementId(id),
            worker: "worker".into(),
            status: Status::Completed,
            text: format!("{id}"),
            error: None,
            structured: None,
        })
    }

    #[test]
    fn accepts_only_the_pinned_executions_and_keeps_settlement_order() -> Result<(), &'static str> {
        let first = Generation::default();
        let second = first.checked_next().ok_or("missing second generation")?;
        let third = second.checked_next().ok_or("missing third generation")?;
        let first_worker = MemberId(1);
        let other = MemberId(2);
        let mut wait = Receipts::new([(first_worker, [first, second].into()), (other, [first].into())]);
        assert!(!wait.accept(first_worker, second, Some((3, example(3)))));
        assert!(wait.accept(other, first, Some((2, example(2)))));
        assert!(wait.accept(first_worker, first, Some((1, example(1)))));
        assert!(!wait.accept(first_worker, first, Some((1, example(1)))));
        assert!(!wait.accept(first_worker, third, Some((4, example(4)))));
        assert_eq!(wait.outstanding().collect::<Vec<_>>(), [first_worker]);
        assert!(wait.accept(first_worker, second, Some((3, example(3)))));
        assert!(wait.outstanding().next().is_none());
        let ids = wait.reports().map(|report| report.id.0).collect::<Vec<_>>();
        assert_eq!(ids, [1, 2, 3]);
        Ok(())
    }
    #[test]
    fn a_worker_that_runs_again_gives_both_results_and_holds_the_wait() -> Result<(), &'static str> {
        let first = Generation::default();
        let second = first.checked_next().ok_or("missing second generation")?;
        let worker = MemberId(1);
        let mut wait = Receipts::new([(worker, [first].into())]);
        assert!(!wait.add(worker, second, Some((1, example(1)))));
        assert!(wait.add(worker, first, Some((1, example(1)))));
        assert!(wait.outstanding_for(worker));
        assert!(wait.accept(worker, first, Some((2, example(2)))));
        assert!(!wait.outstanding_for(worker));
        let ids = wait.reports().map(|report| report.id.0).collect::<Vec<_>>();
        assert_eq!(ids, [1, 2]);
        Ok(())
    }

    #[test]
    fn cancellation_before_a_running_result_retires_only_the_cancelled_generation() -> Result<(), &'static str> {
        let first = Generation::default();
        let second = first.checked_next().ok_or("missing second generation")?;
        let third = second.checked_next().ok_or("missing third generation")?;
        let member = MemberId(1);
        let mut wait = Receipts::new([(member, [first, second, third].into())]);
        assert!(wait.accept(member, second, None));
        assert!(!wait.accept(member, second, None));
        assert!(wait.accept(member, first, Some((1, example(1)))));
        assert!(!wait.accept(member, second, Some((2, example(2)))));
        assert!(wait.accept(member, third, Some((3, example(3)))));
        assert!(wait.outstanding().next().is_none());
        assert_eq!(wait.reports().count(), 2);
        Ok(())
    }

    #[test]
    fn does_not_join_a_generation_cancelled_before_registration() -> Result<(), &'static str> {
        let current = Generation::default();
        let cancelled = current.checked_next().ok_or("missing cancelled generation")?;
        let queued = cancelled.checked_next().ok_or("missing accepted generation")?;
        let worker = MemberId(1);
        let mut wait = Receipts::new([(worker, [current, queued].into())]);
        assert!(!wait.accept(worker, cancelled, None));
        assert!(wait.accept(worker, current, None));
        assert!(wait.accept(worker, queued, Some((1, example(1)))));
        assert!(wait.outstanding().next().is_none());
        Ok(())
    }
}
