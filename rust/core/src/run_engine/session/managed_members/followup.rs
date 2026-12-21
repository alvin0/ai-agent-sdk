//! Keep the stable address separate from each execution's settlement key.
use super::{AdmissionKind, Fault, ManagedMembers, Status, WorkerId};
use crate::{run_engine::session::managed_queue::Followup as QueuePermit, team::settlement_queue::SettlementId};

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd, serde::Deserialize, serde::Serialize)]
#[serde(transparent)]
pub(in crate::run_engine::session) struct Generation(u32);

impl Generation {
    pub(in crate::run_engine::session) fn checked_next(self) -> Option<Self> {
        self.0.checked_add(1).map(Self)
    }

    pub(super) fn receipt(self, id: WorkerId) -> SettlementId {
        SettlementId((u64::from(self.0) << 32) | u64::from(id.value()))
    }
}

pub(in crate::run_engine::session) struct Followup {
    member: WorkerId,
    previous: Generation,
    next: Generation,
    queue: QueuePermit,
    warnings: Vec<String>,
}

impl ManagedMembers {
    pub(in crate::run_engine::session) fn settlement_id(&self, id: WorkerId) -> Option<SettlementId> {
        self.worker(id).map(|worker| worker.generation.receipt(id)).or_else(|| {
            self.archive
                .by_id(id)
                .and_then(|worker| worker.result.as_ref())
                .map(|result| result.receipt)
        })
    }

    pub(in crate::run_engine::session) fn generation(&self, id: WorkerId) -> Option<Generation> {
        self.worker(id).map(|worker| worker.generation)
    }

    pub(in crate::run_engine::session) fn is_closing(&self, id: WorkerId) -> bool {
        self.worker(id).is_some_and(|worker| worker.closing.is_some())
    }

    pub(in crate::run_engine::session) fn available_for_input(&self, id: WorkerId) -> bool {
        self.worker(id).is_some_and(|worker| {
            worker.closing.is_none() && matches!(worker.status, Status::Completed | Status::Failed)
        })
    }

    pub(in crate::run_engine::session) fn plan_followup(
        &self,
        id: WorkerId,
        admission: AdmissionKind,
        generation: Generation,
    ) -> Result<Followup, Fault> {
        let worker = self.worker(id).ok_or(Fault::UnknownWorker)?;
        let previous = worker.generation;
        if worker.closing.is_some() || generation <= previous {
            return Err(Fault::InvalidTransition);
        }
        let queue = self.queue.plan_followup(id, admission)?;
        let active = self
            .records
            .values()
            .filter(|other| matches!(other.status, Status::Pending | Status::Running))
            .map(|other| &other.registration);
        let warnings = self.scope_matches(&worker.registration, active)?;
        Ok(Followup {
            member: id,
            previous,
            next: generation,
            queue,
            warnings,
        })
    }

    pub(in crate::run_engine::session) fn redirect(&mut self, id: WorkerId, next: Generation) -> Result<(), Fault> {
        let worker = self.worker(id).ok_or(Fault::UnknownWorker)?;
        if worker.closing.is_some() || next <= worker.generation {
            return Err(Fault::InvalidTransition);
        }
        self.queue.redirect(id)?;
        let worker = self.worker_mut(id)?;
        worker.generation = next;
        worker.status = Status::Pending;
        worker.result = None;
        worker.error = None;
        worker.failure_status = None;
        Ok(())
    }

    pub(in crate::run_engine::session) fn commit_followup(&mut self, followup: Followup) -> Result<Generation, Fault> {
        let worker = self.worker(followup.member).ok_or(Fault::UnknownWorker)?;
        if worker.generation != followup.previous || worker.closing.is_some() {
            return Err(Fault::InvalidTransition);
        }
        self.queue.commit_followup(followup.queue)?;
        let worker = self.worker_mut(followup.member)?;
        worker.generation = followup.next;
        worker.status = Status::Pending;
        worker.result = None;
        worker.error = None;
        worker.failure_status = None;
        worker.warnings = followup.warnings;
        Ok(worker.generation)
    }
}
