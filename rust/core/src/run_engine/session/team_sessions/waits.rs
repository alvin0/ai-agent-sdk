//! Suspend a team-local tool slot without creating an internal JavaScript promise.
use super::{
    Generation, MemberId,
    coordinator::Coordinator,
    wait_receipts::{End, Receipts},
};
use crate::{
    run_engine::protocol::EffectId,
    team::settlement_queue::{Report, SettlementId},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Fault {
    Cycle,
    AlreadyWaiting,
    DuplicateTarget,
}

pub(super) struct Request {
    pub(super) effect: EffectId,
    /// Target order is preserved for the model's result list.
    pub(super) targets: Vec<MemberId>,
    pub(super) expires_at: Option<f64>,
    pub(super) batch: Option<Box<super::batch_tool::Batch>>,
    pub(super) compatibility: Option<Compatibility>,
    pub(super) receipts: Option<Receipts>,
}

impl Request {
    /// A batch takes the first result of a worker. Any other wait also takes the results of the runs after it.
    pub(super) fn receive(
        &mut self,
        (member, generation): (MemberId, Generation),
        evidence: Option<(usize, &Arc<Report>)>,
        end: End,
    ) -> bool {
        let goes_on = end == End::Interim && self.batch.is_none();
        let evidence = evidence.map(|(order, report)| (order, Arc::clone(report)));
        self.receipts.as_mut().is_some_and(|receipts| {
            if goes_on {
                receipts.add(member, generation, evidence)
            } else {
                receipts.retire((member, generation), evidence, end)
            }
        })
    }
}

pub(super) struct Compatibility {
    /// The names of the targets. A worker can leave the team during the wait.
    pub(super) names: Vec<String>,
    pub(super) peers: Vec<(u32, bool)>,
    pub(super) opened_at: f64,
    pub(super) timeout_ms: Option<f64>,
}

struct Parked {
    request: Request,
    unsettled: BTreeSet<MemberId>,
}

#[derive(Default)]
pub(super) struct Waits {
    parked: BTreeMap<MemberId, Parked>,
    dependents: BTreeMap<MemberId, BTreeSet<MemberId>>,
}

type Direct = BTreeMap<EffectId, (MemberId, Request)>;

impl Waits {
    /// Add live model edges to a snapshot. Parked requests only hold unsettled targets.
    pub(super) fn project(&self, owner: &Coordinator, direct: &Direct) -> Option<crate::interop::WaitGraph> {
        if self.parked.is_empty() && direct.is_empty() {
            return None;
        }
        let mut graph = owner.held_waits();
        let mut add = |from, to| {
            use crate::js_json_utf16::units;
            if let (Ok(sender), Ok(target)) = (owner.member_name(from), owner.member_name(to)) {
                graph.hold(&units(sender), &units(target));
            }
        };
        for (from, wait) in &self.parked {
            for to in &wait.unsettled {
                add(*from, *to);
            }
        }
        for (from, request) in direct.values() {
            for to in &request.targets {
                add(*from, *to);
            }
        }
        Some(graph)
    }

    pub(super) fn park(
        &mut self,
        sender: MemberId,
        request: Request,
        (pending, direct, owner): (impl Fn(MemberId) -> bool, &Direct, Option<&Coordinator>),
    ) -> Result<Option<Request>, Fault> {
        if self.parked.contains_key(&sender) {
            return Err(Fault::AlreadyWaiting);
        }
        let unique = request.targets.iter().copied().collect::<BTreeSet<_>>();
        if unique.len() != request.targets.len() {
            return Err(Fault::DuplicateTarget);
        }
        let unsettled = if let Some(receipts) = &request.receipts {
            receipts.outstanding().collect()
        } else {
            unique
                .into_iter()
                .filter(|&target| pending(target))
                .collect::<BTreeSet<_>>()
        };
        if unsettled.is_empty() {
            return Ok(Some(request));
        }
        if self.can_reach(unsettled.iter().copied(), sender, (direct, owner)) {
            return Err(Fault::Cycle);
        }
        for target in &unsettled {
            self.dependents.entry(*target).or_default().insert(sender);
        }
        self.parked.insert(sender, Parked { request, unsettled });
        Ok(None)
    }

    pub(super) fn settle(
        &mut self,
        (target, generation): (MemberId, Generation),
        (evidence, end): (Option<(usize, &Arc<Report>)>, End),
    ) -> (Vec<(MemberId, Request)>, bool) {
        let mut ready = Vec::new();
        let mut lead_waiting = false;
        let mut suspended = BTreeSet::new();
        for sender in self.dependents.remove(&target).into_iter().flatten() {
            let Some(wait) = self.parked.get_mut(&sender) else {
                continue;
            };
            let accepted = wait.request.receive((target, generation), evidence, end);
            lead_waiting |= accepted && evidence.is_some() && sender == MemberId::LEAD;
            let waiting = match &wait.request.receipts {
                Some(receipts) => receipts.outstanding_for(target),
                None => end != End::Settled,
            };
            if waiting {
                suspended.insert(sender);
                continue;
            }
            wait.unsettled.remove(&target);
            if wait.unsettled.is_empty()
                && let Some(wait) = self.parked.remove(&sender)
            {
                ready.push((sender, wait.request));
            }
        }
        if !suspended.is_empty() {
            self.dependents.insert(target, suspended);
        }
        (ready, lead_waiting)
    }

    pub(super) fn targets_member(&self, member: MemberId) -> bool {
        self.parked.values().any(|wait| wait.request.targets.contains(&member))
    }

    pub(super) fn holds_lead_report(&self, id: SettlementId) -> bool {
        self.parked
            .get(&MemberId::LEAD)
            .and_then(|wait| wait.request.receipts.as_ref())
            .is_some_and(|receipts| receipts.contains_report(id))
    }

    pub(super) fn remaining(&self, sender: MemberId, effect: EffectId, now: f64) -> Option<f64> {
        let wait = self.parked.get(&sender).filter(|wait| wait.request.effect == effect)?;
        wait.request.expires_at.map(|deadline| (deadline - now).max(0.0))
    }

    pub(super) fn expire(&mut self, sender: MemberId, effect: EffectId, now: f64) -> Option<Request> {
        let wait = self.parked.get(&sender)?;
        if wait.request.effect != effect || !wait.request.expires_at.is_some_and(|expiry| now >= expiry) {
            return None;
        }
        self.cancel(sender)
    }

    pub(super) fn parked_effect(&self, member: MemberId) -> Option<EffectId> {
        Some(self.parked.get(&member)?.request.effect)
    }

    pub(super) fn interrupt(&mut self, sender: MemberId, effect: EffectId) -> Option<Request> {
        let wait = self.parked.get(&sender)?;
        if sender != MemberId::LEAD || wait.request.effect != effect || wait.request.batch.is_some() {
            return None;
        }
        self.cancel(sender)
    }

    pub(super) fn cancel(&mut self, sender: MemberId) -> Option<Request> {
        let Parked { request, unsettled } = self.parked.remove(&sender)?;
        for target in unsettled {
            let Some(waiting) = self.dependents.get_mut(&target) else {
                continue;
            };
            waiting.remove(&sender);
            if waiting.is_empty() {
                self.dependents.remove(&target);
            }
        }
        Some(request)
    }

    pub(super) fn can_reach(
        &self,
        targets: impl IntoIterator<Item = MemberId>,
        sender: MemberId,
        (direct, owner): (&Direct, Option<&Coordinator>),
    ) -> bool {
        if let Some(owner) = owner.filter(|owner| owner.has_host_waits())
            && let Ok(name) = owner.member_name(sender)
        {
            use crate::js_json_utf16::units;
            let graph = self.project(owner, direct).unwrap_or_else(|| owner.held_waits());
            let from = units(name);
            return targets
                .into_iter()
                .filter_map(|member| owner.member_name(member).ok())
                .any(|name| graph.would_cycle(&from, &units(name)));
        }
        let mut visited = BTreeSet::new();
        let mut scan = targets.into_iter().collect::<Vec<_>>();
        while let Some(target) = scan.pop() {
            if target == sender {
                return true;
            }
            if !visited.insert(target) {
                continue;
            }
            if let Some(wait) = self.parked.get(&target) {
                scan.extend(wait.unsettled.iter().copied());
            }
            scan.extend(
                direct
                    .values()
                    .filter(|(caller, _)| *caller == target)
                    .flat_map(|(_, request)| request.targets.iter().copied()),
            );
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::{EffectId, End, Fault, Generation, MemberId, Request, Waits};
    use std::collections::BTreeMap;

    fn request(effect: u32, targets: &[u32]) -> Request {
        Request {
            effect: EffectId(effect),
            targets: targets.iter().copied().map(MemberId).collect(),
            expires_at: Some(100.0),
            batch: None,
            compatibility: None,
            receipts: None,
        }
    }

    #[test]
    fn settlement_order_preserves_target_order_and_cleans_reverse_edges() -> Result<(), Fault> {
        for [first, second, third] in [[3, 2, 1], [1, 3, 2], [2, 1, 3]] {
            let mut waits = Waits::default();
            assert!(
                waits
                    .park(MemberId(0), request(4, &[1, 2, 3]), (|_| true, &BTreeMap::new(), None))?
                    .is_none()
            );
            assert!(
                waits
                    .settle((MemberId(first), Generation::default()), (None, End::Settled))
                    .0
                    .is_empty()
            );
            assert!(
                waits
                    .settle((MemberId(second), Generation::default()), (None, End::Settled))
                    .0
                    .is_empty()
            );
            let ready = waits
                .settle((MemberId(third), Generation::default()), (None, End::Settled))
                .0;
            assert!(matches!(ready.as_slice(), [(MemberId(0), request)] if
                request.effect == EffectId(4) && request.targets == [MemberId(1), MemberId(2), MemberId(3)]));
            assert!(waits.dependents.is_empty());
            assert!(waits.parked.is_empty());
        }
        Ok(())
    }

    #[test]
    fn rejects_cycles_and_ignores_late_timer_receipts() -> Result<(), Fault> {
        let mut waits = Waits::default();
        assert!(
            waits
                .park(MemberId(0), request(4, &[1]), (|_| true, &BTreeMap::new(), None))?
                .is_none()
        );
        assert!(
            waits
                .park(MemberId(1), request(3, &[2]), (|_| true, &BTreeMap::new(), None))?
                .is_none()
        );
        assert!(matches!(
            waits.park(MemberId(2), request(2, &[0]), (|_| true, &BTreeMap::new(), None)),
            Err(Fault::Cycle)
        ));
        assert!(waits.expire(MemberId(0), EffectId(3), 100.0).is_none());
        assert!(waits.expire(MemberId(0), EffectId(4), 99.0).is_none());
        assert!(waits.expire(MemberId(0), EffectId(4), 100.0).is_some());
        assert!(
            waits
                .settle((MemberId(1), Generation::default()), (None, End::Settled))
                .0
                .is_empty()
        );
        let (ready, _) = waits.settle((MemberId(2), Generation::default()), (None, End::Settled));
        assert!(matches!(ready.as_slice(), [(MemberId(1), request)] if request.effect == EffectId(3)));
        assert!(waits.parked.is_empty());
        assert!(waits.dependents.is_empty());
        Ok(())
    }
}
