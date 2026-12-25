//! Activate each model-issued worker task on its own settled roster member.
use std::{collections::BTreeSet, sync::Arc};

use super::super::{
    mailbox::{Delivery, Input, OwnedReceipt, Prepared, Record},
    wait_model_inputs::Retirement,
};
use super::input_queue::Fault as QueueFault;
use super::{
    AdmissionKind, Coordinator, Generation, ManagedFault, MemberId, RosterFault, Stamp, Status, TeamRun, WireFault,
    WorkerTerminal, worker_id,
};
use super::{followups::Activation, redirects::Cancellation};
use crate::run_engine::{Fault, ModelFailure, Reason};
use crate::team::settlement_queue::Report;

pub(super) struct Task {
    content: Content,
    submitted: Stamp,
}

enum Content {
    Deferred(Box<Prepared>),
    Audited(crate::run_engine::history_log::HeldInput),
}

impl Content {
    fn deliver(
        self,
        owner: &mut Coordinator,
        session: &mut super::JsonSession,
    ) -> Result<Option<Record>, ManagedFault> {
        match self {
            Self::Deferred(prepared) => {
                let observing = owner.timeline.observing();
                owner
                    .deliver_message(*prepared, |message| session.inject_message(message))
                    .map(|record| observing.then(|| record.clone()))
            }
            Self::Audited(message) => {
                session.accept_held_input(message)?;
                Ok(None)
            }
        }
    }
}

impl Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn worker_input_allowed(&self, sender: MemberId) -> bool {
        sender == MemberId::LEAD
            || matches!(
                self.member_tool_access(sender),
                crate::team::managed_prompt::Tools::Full
            )
    }

    pub(in crate::run_engine::session::team_sessions) const fn worker_inputs_protected(&self) -> bool {
        self.protected_workers
    }

    pub(in crate::run_engine::session::team_sessions) fn model_input_generations(
        &self,
        member: MemberId,
    ) -> Result<(Generation, BTreeSet<Generation>), ManagedFault> {
        let current = self
            .members
            .generation(worker_id(member)?)
            .ok_or(RosterFault::UnknownWorker)?;
        let generations = std::iter::once(current).chain(self.model_inputs.generations(member));
        Ok((current, generations.collect()))
    }
}

impl TeamRun {
    pub(in crate::run_engine::session::team_sessions) fn accept_model_input(
        &mut self,
        (sender, target): (MemberId, MemberId),
        (input, interrupt): (String, bool),
        stamp: &Stamp,
    ) -> Result<(), ManagedFault> {
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if owner.closing {
            return Err(WireFault::Run(Fault::Finished).into());
        }
        let worker = worker_id(target)?;
        let worker_status = owner.members.status(worker).ok_or(RosterFault::UnknownWorker)?;
        if worker_status == Status::Closed || owner.members.is_closing(worker) {
            return Err(RosterFault::UnknownWorker.into());
        }
        let current = owner.members.generation(worker).ok_or(RosterFault::UnknownWorker)?;
        let prepared = owner.frame_message((sender, target), (Input::Text(input), Delivery::Quiet), &stamp.at)?;
        let submitted = stamp.clone();
        let content = Content::Deferred(Box::new(prepared));
        let available = completed(worker_status);
        if !interrupt {
            owner
                .model_inputs
                .accept((target, current, available), Task { content, submitted })?;
            return Ok(());
        }
        // The task of a worker without a session cannot be replaced.
        if owner.timeline.awaits_admission(target) {
            let name = owner.member_name(target)?;
            return Err(ManagedFault::Roster {
                code: "TEAM_WORKER_NOT_READY",
                message: format!("unknown worker '{name}'"),
            });
        }
        owner.model_inputs.check_replacement(target, current)?;
        if !available {
            owner.redirects.check(target, current).map_err(WireFault::Run)?;
        }
        let discarded = owner.model_inputs.cancel_queued(target);
        let generation = owner
            .model_inputs
            .accept((target, current, available), Task { content, submitted })?;
        if !available
            && let Some(cancel) = owner
                .redirects
                .request(target, current, generation)
                .map_err(WireFault::Run)?
        {
            self.redirects.push(cancel);
        }
        for cancelled in discarded {
            self.retire_input_report((target, cancelled), Retirement::Removed, Some(stamp))?;
        }
        Ok(())
    }

    pub(super) fn accept_audited_input(
        &mut self,
        (sender, target): (super::messages::Sender, MemberId),
        (input, delivery): (Input, Delivery),
        stamp: &Stamp,
    ) -> Result<(OwnedReceipt, Option<Record>), ManagedFault> {
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if owner.closing {
            return Err(WireFault::Run(Fault::Finished).into());
        }
        let worker = worker_id(target)?;
        let status = owner.members.status(worker).ok_or(RosterFault::UnknownWorker)?;
        if status == Status::Closed || owner.members.is_closing(worker) {
            return Err(RosterFault::UnknownWorker.into());
        }
        let current = owner.members.generation(worker).ok_or(RosterFault::UnknownWorker)?;
        let prepared = owner.frame_message((sender, target), (input, delivery), &stamp.at)?;
        owner.mailbox.check_prepared(&prepared)?;
        let receipt = prepared.receipt();
        let session = self
            .sessions
            .get(&target)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let reserved = owner.model_inputs.audit_reservations(target);
        let staged = prepared.stage(|message| {
            let input = session.hold_input(reserved, message)?;
            let bytes = input.reserved();
            let task = Task {
                content: Content::Audited(input),
                submitted: stamp.clone(),
            };
            owner
                .model_inputs
                .accept_host((target, current, completed(status)), task, bytes)?;
            Ok::<_, ManagedFault>(())
        })?;
        let record = owner.mailbox.publish(staged)?;
        owner.timeline.record();
        Ok((receipt, owner.timeline.observing().then(|| record.clone())))
    }

    pub(in crate::run_engine::session::team_sessions) fn resume_worker_redirect(
        &mut self,
        receipt: Cancellation,
        stamp: &Stamp,
    ) -> Result<Vec<MemberId>, ManagedFault> {
        let member = receipt.member;
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let worker = worker_id(member)?;
        if owner.closing || owner.members.status(worker) == Some(Status::Closed) || owner.members.is_closing(worker) {
            return Ok(Vec::new());
        }
        let session = self
            .sessions
            .get_mut(&member)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if session.active.is_some() || session.compaction.is_some() {
            return Err(WireFault::Run(Fault::AlreadyStarted).into());
        }
        let generation = owner.redirects.finish(receipt).map_err(WireFault::Run)?;
        let Task { content, .. } = owner.model_inputs.start(member, generation)?;
        let delivered = content.deliver(owner, session);
        owner.members.redirect(worker, generation)?;
        if let Err(error) = delivered {
            let report = owner.fail_model_input((member, generation), error, stamp)?;
            self.retire_input_report((member, generation), Retirement::Settled(report), Some(stamp))?;
            return Ok(Vec::new());
        }
        if let Some(record) = delivered? {
            owner.timeline.message_accepted(record);
        }
        owner.timeline.pending_activation(member, true);
        self.activations.push(Activation {
            member,
            generation,
            wake: false,
        });
        owner.ready(Some(stamp))
    }

    pub(in crate::run_engine::session::team_sessions) fn activate_model_inputs(
        &mut self,
    ) -> Result<Vec<MemberId>, ManagedFault> {
        let Some(owner) = self.managed.as_mut().filter(|owner| !owner.closing) else {
            return Ok(Vec::new());
        };
        let ready = owner.model_inputs.candidates().collect::<Vec<_>>();
        let mut activated = false;
        let mut failures = Vec::new();
        for target in ready {
            let id = worker_id(target)?;
            if !owner.members.available_for_input(id) {
                continue;
            }
            let generation = owner
                .model_inputs
                .next(target)
                .ok_or(WireFault::Run(Fault::CompletionOrder))?
                .0;
            let admission = match owner.members.plan_followup(id, AdmissionKind::Queued, generation) {
                Ok(admission) => admission,
                Err(RosterFault::Capacity { .. } | RosterFault::WriteScopeConflict(_)) => continue,
                Err(error) => return Err(error.into()),
            };
            let Task { content, submitted } = owner.model_inputs.start(target, generation)?;
            let session = self
                .sessions
                .get_mut(&target)
                .ok_or(WireFault::Run(Fault::CompletionOrder))?;
            let model_followup = matches!(content, Content::Deferred(_));
            let delivery = content.deliver(owner, session);
            let activation = owner.commit_followup((target, admission), model_followup)?;
            if activation.generation != generation {
                return Err(WireFault::Run(Fault::CompletionOrder).into());
            }
            let record = match delivery {
                Ok(record) => record,
                Err(error) => {
                    let report = owner.fail_model_input((target, generation), error, &submitted)?;
                    failures.push(((target, generation), report, submitted));
                    continue;
                }
            };
            if let Some(record) = record {
                owner.timeline.message_accepted(record);
            }
            self.activations.push(activation);
            activated = true;
        }
        let ready = if activated { owner.ready(None)? } else { Vec::new() };
        for (target, report, stamp) in failures {
            self.retire_input_report(target, Retirement::Settled(report), Some(&stamp))?;
        }
        Ok(ready)
    }
}

impl Coordinator {
    fn fail_model_input(
        &mut self,
        (target, generation): (MemberId, Generation),
        error: ManagedFault,
        stamp: &Stamp,
    ) -> Result<Option<Arc<Report>>, ManagedFault> {
        let result = self.members.settle(
            worker_id(target)?,
            WorkerTerminal {
                reason: Reason::Error {
                    failure: ModelFailure::local("TEAM_INPUT_DELIVERY_FAILED", error.to_string()),
                },
                error: None,
                text: String::new(),
                completed: false,
                yielded: false,
                timeout_ms: None,
                structured: None,
            },
        )?;
        self.model_inputs.settle(target, generation);
        self.timeline.worker_settled(target, (Status::Failed, false));
        self.timeline.observe_settlement(target, (Status::Failed, false), stamp);
        Ok(result.map(Arc::new))
    }
}

impl From<QueueFault> for ManagedFault {
    fn from(error: QueueFault) -> Self {
        match error {
            QueueFault::Capacity { .. } => Self::Argument {
                code: "TEAM_PENDING_INPUT_LIMIT",
                message: "Wait for a worker result before sending more tasks.".into(),
            },
            QueueFault::Exhausted => WireFault::Run(Fault::IdExhausted).into(),
            QueueFault::Stale => WireFault::Run(Fault::CompletionOrder).into(),
        }
    }
}

fn completed(status: Status) -> bool {
    matches!(status, Status::Completed | Status::Failed)
}
