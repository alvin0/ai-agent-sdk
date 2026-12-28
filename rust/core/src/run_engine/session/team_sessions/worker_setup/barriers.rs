//! Wake a spawn result after the setup slots it commissioned have settled.
use super::MemberId;
use crate::run_engine::EffectId;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(in crate::run_engine::session::team_sessions) enum Caller {
    Managed(MemberId, EffectId),
    Public(MemberId, EffectId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::run_engine::session::team_sessions) enum Fault {
    AlreadyParked,
    DuplicateWorker,
}

struct Group<Continuation> {
    continuation: Continuation,
    waiting: BTreeSet<MemberId>,
}

pub(in crate::run_engine::session::team_sessions) struct Barriers<Continuation> {
    groups: BTreeMap<Caller, Group<Continuation>>,
    owners: BTreeMap<MemberId, Caller>,
}

impl<Continuation> Default for Barriers<Continuation> {
    fn default() -> Self {
        Self {
            groups: BTreeMap::new(),
            owners: BTreeMap::new(),
        }
    }
}

impl<Continuation> Barriers<Continuation> {
    pub(in crate::run_engine::session::team_sessions) fn park(
        &mut self,
        caller: Caller,
        ready: Vec<MemberId>,
        continuation: Continuation,
    ) -> Result<Option<Continuation>, Fault> {
        if self.groups.contains_key(&caller) {
            return Err(Fault::AlreadyParked);
        }
        if ready.is_empty() {
            return Ok(Some(continuation));
        }
        let len = ready.len();
        let waiting = ready.into_iter().collect::<BTreeSet<_>>();
        if waiting.len() != len || waiting.iter().any(|id| self.owners.contains_key(id)) {
            return Err(Fault::DuplicateWorker);
        }
        self.owners.extend(waiting.iter().map(|&worker| (worker, caller)));
        self.groups.insert(caller, Group { continuation, waiting });
        Ok(None)
    }

    pub(in crate::run_engine::session::team_sessions) fn finish(
        &mut self,
        worker: MemberId,
        progress: impl FnOnce(&mut Continuation),
    ) -> Option<(Caller, Continuation)> {
        let caller = self.owners.remove(&worker)?;
        let group = self.groups.get_mut(&caller)?;
        group.waiting.remove(&worker);
        progress(&mut group.continuation);
        if group.waiting.is_empty() {
            return self.groups.remove(&caller).map(|group| (caller, group.continuation));
        }
        None
    }

    pub(in crate::run_engine::session::team_sessions) fn waiting(
        &self,
        caller: Caller,
    ) -> Option<impl Iterator<Item = MemberId> + '_> {
        self.groups.get(&caller).map(|group| group.waiting.iter().copied())
    }

    /// The workers that tool calls of this member are setting up.
    pub(in crate::run_engine::session::team_sessions) fn commissioned(
        &self,
        member: MemberId,
    ) -> impl Iterator<Item = MemberId> + '_ {
        self.owners
            .iter()
            .filter(move |(_, caller)| matches!(caller, Caller::Public(owner, _) if *owner == member))
            .map(|(&worker, _)| worker)
    }

    pub(in crate::run_engine::session::team_sessions) fn cancel(
        &mut self,
        caller: Caller,
    ) -> Option<(BTreeSet<MemberId>, Continuation)> {
        let group = self.groups.remove(&caller)?;
        for worker in &group.waiting {
            self.owners.remove(worker);
        }
        Some((group.waiting, group.continuation))
    }
}

#[cfg(test)]
mod tests {
    use super::{Barriers, Caller, EffectId, Fault, MemberId};

    #[test]
    fn only_initially_ready_workers_hold_a_spawn_and_each_can_finish_once() -> Result<(), Fault> {
        for ready in [[MemberId(1), MemberId(2)], [MemberId(2), MemberId(1)]] {
            let mut state = Barriers::default();
            let caller = Caller::Managed(MemberId::LEAD, EffectId(0));
            assert_eq!(state.park(caller, ready.to_vec(), Vec::new())?, None);
            assert_eq!(state.waiting(caller).map(Iterator::count), Some(2));
            let [first, second] = ready;
            assert_eq!(state.finish(MemberId(3), |_| {}), None);
            assert_eq!(state.finish(first, |done| done.push(first)), None);
            assert_eq!(state.finish(first, |_| {}), None);
            assert_eq!(state.waiting(caller).map(Iterator::count), Some(1));
            assert_eq!(
                state.finish(second, |done| done.push(second)),
                Some((caller, vec![first, second]))
            );
            assert!(state.waiting(caller).is_none());
            assert_eq!(state.finish(second, |_| {}), None);
        }
        Ok(())
    }

    #[test]
    fn cancelling_one_caller_does_not_touch_another_or_accept_its_late_setup() -> Result<(), Fault> {
        let mut state = Barriers::default();
        let first = Caller::Managed(MemberId::LEAD, EffectId(0));
        let second = Caller::Public(MemberId::LEAD, EffectId(0));
        let (one, two) = (MemberId(1), MemberId(2));
        assert_eq!(state.park(first, vec![one], "first")?, None);
        assert_eq!(
            state.park(second, vec![one, two], "duplicate"),
            Err(Fault::DuplicateWorker)
        );
        assert_eq!(state.park(second, vec![two], "second")?, None);
        assert_eq!(state.cancel(first), Some(([one].into(), "first")));
        assert_eq!(state.finish(one, |_| {}), None);
        assert_eq!(state.finish(two, |_| {}), Some((second, "second")));
        Ok(())
    }
}
