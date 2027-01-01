//! Reserve a batch's original worker receipts until its factory gate opens.
use super::super::{Generation, MemberId, wait_receipts::Receipts};
use super::barriers::Caller;
use crate::team::settlement_queue::{Report, SettlementId};
use std::{collections::BTreeMap, sync::Arc};

struct Batch {
    targets: Vec<MemberId>,
    receipts: Receipts,
}

#[derive(Default)]
pub(in crate::run_engine::session::team_sessions) struct Captures {
    joins: BTreeMap<Caller, Batch>,
    owner: BTreeMap<MemberId, Caller>,
}

impl Captures {
    pub(in crate::run_engine::session::team_sessions) fn reserve(
        &mut self,
        caller: Caller,
        targets: Vec<MemberId>,
        receipts: Receipts,
    ) -> Option<()> {
        if self.joins.contains_key(&caller) || targets.iter().any(|target| self.owner.contains_key(target)) {
            return None;
        }
        self.owner.extend(targets.iter().map(|&target| (target, caller)));
        self.joins.insert(caller, Batch { targets, receipts });
        Some(())
    }

    pub(in crate::run_engine::session::team_sessions) fn accept(
        &mut self,
        (target, generation): (MemberId, Generation),
        report: Option<(usize, &Arc<Report>)>,
        end: super::super::wait_receipts::End,
    ) -> Option<Caller> {
        let caller = *self.owner.get(&target)?;
        let batch = self.joins.get_mut(&caller)?;
        let saved = report.map(|(order, row)| (order, Arc::clone(row)));
        batch
            .receipts
            .retire((target, generation), saved, end)
            .then_some(caller)
    }

    pub(in crate::run_engine::session::team_sessions) fn holds_lead_report(&self, id: SettlementId) -> bool {
        self.joins
            .iter()
            .any(|(caller, batch)| caller.owner() == MemberId::LEAD && batch.receipts.contains_report(id))
    }

    pub(in crate::run_engine::session::team_sessions) fn release(&mut self, caller: Caller) -> Option<Receipts> {
        let batch = self.joins.remove(&caller)?;
        for worker in batch.targets {
            self.owner.remove(&worker);
        }
        Some(batch.receipts)
    }
}

impl Caller {
    pub(in crate::run_engine::session::team_sessions) const fn owner(self) -> MemberId {
        match self {
            Self::Managed(member, _) | Self::Public(member, _) => member,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Caller, Captures, Generation, MemberId, Receipts, Report, SettlementId};
    use crate::{run_engine::EffectId, team::settlement_queue::Status};
    use std::sync::Arc;

    #[test]
    fn reserves_fast_report_before_sibling_setup_and_releases_it_once() -> Result<(), &'static str> {
        let mut captures = Captures::default();
        let first = MemberId(1);
        let second = MemberId(2);
        let generation = Generation::default();
        let caller = Caller::Managed(MemberId::LEAD, EffectId(3));
        let target = vec![first, second];
        let receipts = Receipts::new(target.iter().copied().map(|member| (member, [generation].into())));
        captures.reserve(caller, target, receipts).ok_or("reservation failed")?;
        let fast = Arc::new(Report {
            id: SettlementId(1),
            worker: "first".into(),
            status: Status::Completed,
            text: "early evidence".into(),
            error: None,
            structured: None,
        });
        assert_eq!(
            captures.accept(
                (first, generation),
                Some((1, &fast)),
                crate::run_engine::session::team_sessions::wait_receipts::End::Settled
            ),
            Some(caller)
        );
        assert_eq!(
            captures.accept(
                (first, generation),
                Some((1, &fast)),
                crate::run_engine::session::team_sessions::wait_receipts::End::Settled
            ),
            None
        );
        assert!(captures.holds_lead_report(fast.id));
        let receipts = captures.release(caller).ok_or("capture missing")?;
        assert!(!captures.holds_lead_report(fast.id));
        assert_eq!(receipts.outstanding().collect::<Vec<_>>(), [second]);
        assert_eq!(
            receipts.reports().map(|report| report.id).collect::<Vec<_>>(),
            [fast.id]
        );
        assert!(captures.release(caller).is_none());
        Ok(())
    }
}
