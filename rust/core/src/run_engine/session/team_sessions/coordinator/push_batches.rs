//! Finish each push batch once without re-projecting its roster at every settlement.
use super::{ManagedFault, MemberId, Status};
use crate::run_engine::{Fault, wire::WireFault};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
struct BatchId(u32);

#[derive(Clone, Copy)]
struct Slot {
    batch: BatchId,
    row: usize,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum State {
    Pending,
    Completed,
    Empty,
    Failed,
    Closed,
}

#[derive(Serialize)]
pub(super) struct Coverage {
    completed: u32,
    failed: Vec<String>,
    pending: Vec<String>,
    deficit: Vec<String>,
}

struct Batch {
    remaining: usize,
    items: Vec<(String, State)>,
}

#[derive(Default)]
pub(super) struct PushBatches {
    next: u32,
    /// The lead holds its own session during the control. If every delivery
    /// failed, the caller receives coverage there without a worker wake.
    pub(super) immediate: Option<Coverage>,
    batches: BTreeMap<BatchId, Batch>,
    slots: BTreeMap<MemberId, Slot>,
    /// The workers of the calls that wait for a whole batch, and if their setup
    /// failed. The team forgets a worker whose setup failed.
    joined: BTreeMap<MemberId, bool>,
}

impl State {
    fn from_result(status: Status, usable: bool) -> Self {
        match status {
            Status::Completed if usable => Self::Completed,
            Status::Completed => Self::Empty,
            Status::Failed => Self::Failed,
            Status::Closed => Self::Closed,
            Status::Pending | Status::Running => Self::Pending,
        }
    }
}

impl PushBatches {
    pub(super) fn join(&mut self, members: impl IntoIterator<Item = MemberId>) {
        self.joined.extend(members.into_iter().map(|member| (member, false)));
    }

    pub(super) fn leave(&mut self, members: &[MemberId]) {
        self.joined.retain(|member, _| !members.contains(member));
    }

    pub(super) fn setup_failed(&mut self, member: MemberId) {
        if let Some(failed) = self.joined.get_mut(&member) {
            *failed = true;
        }
    }

    pub(super) fn forgot_failure(&self, member: MemberId) -> bool {
        self.joined.get(&member) == Some(&true)
    }

    pub(super) fn register(
        &mut self,
        members: &[super::batch::BatchMember],
        retained: Option<&[(Status, bool)]>,
    ) -> Result<(), ManagedFault> {
        if retained.is_some_and(|rows| rows.len() != members.len()) {
            return Err(WireFault::Run(Fault::CompletionOrder).into());
        }
        let id = BatchId(self.next);
        let mut items = Vec::with_capacity(members.len());
        let mut remaining = 0;
        for (row, member) in members.iter().enumerate() {
            let state = if member.refusal.is_some() {
                State::Failed
            } else {
                retained
                    .and_then(|rows| rows.get(row))
                    .map_or(State::Pending, |&(status, usable)| State::from_result(status, usable))
            };
            if state == State::Pending && self.slots.contains_key(&member.member) {
                return Err(WireFault::Run(Fault::CompletionOrder).into());
            }
            remaining += usize::from(state == State::Pending);
            items.push((member.coverage_id.clone(), state));
        }
        if remaining == 0 {
            self.immediate = Some(Batch { remaining, items }.coverage());
            return Ok(());
        }
        self.next = self.next.checked_add(1).ok_or(WireFault::Run(Fault::IdExhausted))?;
        for (row, (member, (_, state))) in members.iter().zip(&items).enumerate() {
            if *state == State::Pending {
                self.slots.insert(member.member, Slot { batch: id, row });
            }
        }
        self.batches.insert(id, Batch { remaining, items });
        Ok(())
    }

    pub(super) fn settle(
        &mut self,
        member: MemberId,
        status: Status,
        usable: bool,
    ) -> Result<Option<Coverage>, ManagedFault> {
        let result = State::from_result(status, usable);
        if result == State::Pending {
            return Ok(None);
        }
        let Some(slot) = self.slots.remove(&member) else {
            return Ok(None);
        };
        let batch = self
            .batches
            .get_mut(&slot.batch)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let (_, state) = batch
            .items
            .get_mut(slot.row)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        *state = result;
        batch.remaining = batch
            .remaining
            .checked_sub(1)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if batch.remaining != 0 {
            return Ok(None);
        }
        let batch = self
            .batches
            .remove(&slot.batch)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        Ok(Some(batch.coverage()))
    }
}

impl Batch {
    fn coverage(self) -> Coverage {
        let mut coverage = Coverage {
            completed: 0,
            failed: Vec::new(),
            pending: Vec::new(),
            deficit: Vec::new(),
        };
        for (id, state) in self.items {
            match state {
                State::Completed => coverage.completed = coverage.completed.saturating_add(1),
                State::Pending => coverage.pending.push(id),
                State::Failed => {
                    coverage.failed.push(id.clone());
                    coverage.deficit.push(id);
                }
                State::Closed | State::Empty => coverage.deficit.push(id),
            }
        }
        coverage
    }
}

#[cfg(test)]
mod tests {
    use super::{MemberId, PushBatches, Status};
    use crate::run_engine::session::team_sessions::coordinator::batch::BatchMember;
    use serde_json::json;

    #[test]
    fn partial_join_keeps_completed_rows_without_reclaiming_their_members() -> Result<(), Box<dyn std::error::Error>> {
        let members = (1..=3)
            .map(|id| BatchMember {
                refusal: None,
                member: MemberId(id),
                coverage_id: id.to_string(),
            })
            .collect::<Vec<_>>();
        let mut batches = PushBatches::default();
        let rows = [
            (Status::Completed, true),
            (Status::Running, false),
            (Status::Failed, false),
        ];
        batches.register(&members, Some(&rows))?;
        assert!(!batches.slots.contains_key(&MemberId(1)));
        assert!(!batches.slots.contains_key(&MemberId(3)));
        assert!(batches.settle(MemberId(1), Status::Failed, false)?.is_none());
        let report = batches.settle(MemberId(2), Status::Completed, true)?;
        assert_eq!(
            serde_json::to_value(report)?,
            json!({"completed":2,"pending":[],"failed":["3"],"deficit":["3"]})
        );
        assert!(batches.settle(MemberId(2), Status::Completed, true)?.is_none());
        Ok(())
    }

    #[test]
    fn preserves_input_order_and_counts_only_usable_completions() -> Result<(), Box<dyn std::error::Error>> {
        for order in [[2, 0, 3, 1], [0, 3, 1, 2], [3, 1, 0, 2], [1, 2, 3, 0]] {
            let batches = &mut PushBatches::default();
            let members = (0..4)
                .map(|id| BatchMember {
                    refusal: None,
                    member: MemberId(id + 1),
                    coverage_id: format!("row-{id}"),
                })
                .collect::<Vec<_>>();
            batches.register(&members, None)?;
            let common = [
                (Status::Failed, false),
                (Status::Closed, false),
                (Status::Completed, false),
                (Status::Completed, true),
            ];
            let mut final_coverage = None;
            for index in order {
                let item = members.get(index).ok_or("missing worker")?;
                let &(status, usable) = common.get(index).ok_or("missing outcome")?;
                let coverage = batches.settle(item.member, status, usable)?;
                assert!(coverage.is_none() || final_coverage.is_none());
                final_coverage = final_coverage.or(coverage);
                assert!(batches.settle(item.member, status, usable)?.is_none());
            }
            assert_eq!(
                serde_json::to_value(final_coverage)?,
                json!({
                    "completed": 1, "pending": [], "failed": ["row-0"], "deficit": ["row-0", "row-1", "row-2"],
                })
            );
        }
        Ok(())
    }
}
