//! Keep the stable address separate from each execution's settlement key.
use super::{Fault, ManagedMembers, ResultRecord, Status, Trigger, WorkerId};
use crate::{
    run_engine::session::host_member_outcome::Status as OutcomeStatus,
    team::settlement_queue::{Report, SettlementId},
};

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd, serde::Deserialize, serde::Serialize)]
#[serde(transparent)]
pub(in crate::run_engine::session) struct Generation(u32);

impl Generation {
    pub(in crate::run_engine::session) fn checked_next(self) -> Option<Self> {
        self.0.checked_add(1).map(Self)
    }
}

/// What a worker had reached before its current run.
pub(super) struct Previous {
    receipt: SettlementId,
    pub(super) status: Status,
    pub(super) result: Option<ResultRecord>,
    pub(super) error: Option<String>,
    pub(super) failure_status: Option<OutcomeStatus>,
    /// A report that waits for the end of the current run.
    report: Option<Report>,
}

/// The two receipts name the same result. The report is one that nobody has seen.
pub(in crate::run_engine::session) struct Restored {
    pub(in crate::run_engine::session) receipts: [SettlementId; 2],
    pub(in crate::run_engine::session) report: Option<Report>,
}

impl super::Worker {
    /// Each run has its own receipt.
    pub(super) fn receipt(&self, id: WorkerId) -> SettlementId {
        self.generation.receipt(id, self.reruns)
    }
}

impl Generation {
    fn receipt(self, id: WorkerId, reruns: u32) -> SettlementId {
        let run = self.0.saturating_add(reruns);
        SettlementId((u64::from(run) << 32) | u64::from(id.value()))
    }
}

impl super::Worker {
    /// The last finished run, while a later one has reached nothing yet.
    pub(super) fn last_run(&self) -> Option<&Previous> {
        self.previous
            .as_ref()
            .filter(|_| self.result.is_none() && self.error.is_none())
    }

    /// The finished run, while the worker only answers a message that came too late for it.
    pub(super) fn late_answer(&self) -> Option<&Previous> {
        self.last_run().filter(|previous| previous.report.is_some())
    }

    /// Whether a host that waits for the worker waits for its current run. An input of a model or a
    /// late message starts a run that belongs to them.
    pub(in crate::run_engine::session) fn awaited(&self) -> bool {
        let owned = self.previous.is_some() && self.trigger == Trigger::Input || self.late_answer().is_some();
        matches!(self.status, Status::Pending | Status::Running) && !owned
    }

    /// Whether the worker is at work on an input of a model, and not on its first task.
    pub(in crate::run_engine::session) fn answers_input(&self) -> bool {
        self.trigger == Trigger::Input && matches!(self.status, Status::Running)
    }

    /// Take the result away and keep it for the case that somebody stops the next run.
    pub(super) fn retire(&mut self, id: WorkerId, report: Option<Report>) -> Previous {
        Previous {
            receipt: self.receipt(id),
            status: self.status,
            result: self.result.take(),
            error: self.error.take(),
            failure_status: self.failure_status.take(),
            report,
        }
    }
}

impl ManagedMembers {
    pub(in crate::run_engine::session) fn settlement_id(&self, id: WorkerId) -> Option<SettlementId> {
        self.worker(id).map(|worker| worker.receipt(id)).or_else(|| {
            self.archive
                .by_id(id)
                .and_then(|worker| worker.result.as_ref())
                .map(|result| result.receipt)
        })
    }

    pub(in crate::run_engine::session) fn generation(&self, id: WorkerId) -> Option<Generation> {
        self.worker(id).map(|worker| worker.generation)
    }

    pub(in crate::run_engine::session) fn queued_timeout(
        &mut self,
        id: WorkerId,
        generation: Generation,
        error: &str,
    ) -> Result<Report, Fault> {
        let worker = self.worker_mut(id)?;
        worker.error = Some(error.into());
        worker.failure_status = Some(OutcomeStatus::Failed);
        worker.result = None;
        Ok(Report {
            id: generation.receipt(id, worker.reruns),
            worker: worker.registration.name.clone(),
            status: crate::team::settlement_queue::Status::Failed,
            text: String::new(),
            error: Some(error.into()),
            structured: None,
        })
    }

    pub(in crate::run_engine::session) fn input_limit(&self, id: WorkerId) -> Option<u32> {
        let worker = self.worker(id)?;
        worker.input_limit
    }

    pub(in crate::run_engine::session) fn set_input_limit(
        &mut self,
        id: WorkerId,
        limit: Option<u32>,
    ) -> Result<(), Fault> {
        self.worker_mut(id)?.input_limit = limit;
        Ok(())
    }

    pub(in crate::run_engine::session) fn is_closing(&self, id: WorkerId) -> bool {
        self.worker(id).is_some_and(|worker| worker.closing.is_some())
    }

    pub(in crate::run_engine::session) fn available_for_input(&self, id: WorkerId) -> bool {
        self.worker(id).is_some_and(|worker| {
            worker.closing.is_none() && matches!(worker.status, Status::Completed | Status::Failed)
        })
    }

    /// An input for an idle worker needs a free slot and free write scopes, like a new worker.
    pub(in crate::run_engine::session) fn check_followup(&self, id: WorkerId) -> Result<(), Fault> {
        let worker = self.worker(id).ok_or(Fault::UnknownWorker)?;
        self.queue.check_followup(id)?;
        let active = self
            .records
            .values()
            .filter(|other| matches!(other.status, Status::Pending | Status::Running))
            .map(|other| &other.registration);
        self.scope_matches(&worker.registration, active).map(|_| ())
    }

    pub(in crate::run_engine::session) fn has_slot(&self) -> bool {
        self.queue.has_slot()
    }

    pub(in crate::run_engine::session) fn redirect(&mut self, id: WorkerId, next: Generation) -> Result<(), Fault> {
        let worker = self.worker(id).ok_or(Fault::UnknownWorker)?;
        if worker.closing.is_some() || next <= worker.generation {
            return Err(Fault::InvalidTransition);
        }
        self.queue.redirect(id)?;
        let worker = self.worker_mut(id)?;
        worker.trigger = Trigger::Input;
        worker.generation = next;
        worker.status = Status::Pending;
        worker.result = None;
        worker.error = None;
        worker.failure_status = None;
        Ok(())
    }

    /// End a run that nobody asked for and that somebody stopped. The worker is again what it was
    /// before.
    pub(in crate::run_engine::session) fn restore(&mut self, id: WorkerId) -> Result<Option<Restored>, Fault> {
        let worker = self.worker_mut(id)?;
        let Some(previous) = worker.previous.take() else {
            return Ok(None);
        };
        self.queue.settle(id, previous.status)?;
        let worker = self.worker_mut(id)?;
        let current = worker.receipt(id);
        worker.status = previous.status;
        worker.result = previous.result;
        worker.error = previous.error;
        worker.failure_status = previous.failure_status;
        if let Some(result) = &mut worker.result {
            result.receipt = current;
        }
        worker.publish_dependency_evidence();
        Ok(Some(Restored {
            receipts: [previous.receipt, current],
            report: previous.report,
        }))
    }

    pub(in crate::run_engine::session) fn commit_followup(
        &mut self,
        id: WorkerId,
        (next, trigger): (Generation, Trigger),
    ) -> Result<(), Fault> {
        let worker = self.worker(id).ok_or(Fault::UnknownWorker)?;
        if worker.closing.is_some() || next <= worker.generation {
            return Err(Fault::InvalidTransition);
        }
        self.queue.commit_followup(id)?;
        let worker = self.worker_mut(id)?;
        worker.previous = Some(worker.retire(id, None));
        worker.trigger = trigger;
        worker.generation = next;
        worker.status = Status::Pending;
        self.hold_dependents(id, false);
        Ok(())
    }
}
