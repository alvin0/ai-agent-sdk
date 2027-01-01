//! Activate each model-issued worker task on its own settled roster member.
use std::collections::BTreeSet;

use super::super::{
    mailbox::{Delivery, Input, OwnedReceipt, Prepared, Record},
    timeline::Item,
    wait_model_inputs::Retirement,
};
use super::input_queue::{Fault as QueueFault, InputQueue};
use super::{
    Coordinator, Generation, ManagedFault, MemberId, RosterFault, Stamp, Status, TeamRun, WireFault, worker_id,
};
use super::{followups::Activation, redirects::Cancellation};
use crate::model::Message;
use crate::run_engine::{Fault, history_log::HeldInput};

pub(super) struct Task {
    content: Content,
    submitted: Stamp,
}

enum Content {
    Deferred(Box<Prepared>),
    Audited(Vec<HeldInput>),
}

impl Content {
    fn deliver(
        self,
        owner: &mut Coordinator,
        (member, session): (MemberId, &mut super::JsonSession),
    ) -> Result<Option<Record>, ManagedFault> {
        match self {
            Self::Deferred(prepared) => {
                if owner.sends_through_host() {
                    owner.hold_for_host(member, prepared.hold());
                    return Ok(None);
                }
                let observing = owner.timeline.observing();
                owner
                    .deliver_message(*prepared, |message| session.inject_message(message))
                    .map(|record| observing.then(|| record.clone()))
            }
            Self::Audited(messages) => {
                for message in messages {
                    session.accept_held_input(message)?;
                }
                Ok(None)
            }
        }
    }
}

impl Coordinator {
    fn check_pending_inputs(&mut self, sender: MemberId, stamp: &Stamp) -> Result<(), ManagedFault> {
        let Some(used) = self.model_inputs.full() else {
            return Ok(());
        };
        let member = self.member_name(sender)?.to_owned();
        self.timeline.emit_member(sender, stamp, |_| {
            Some(Item::PeerBudget {
                member,
                budget: "pending-inputs",
                action: "exhausted",
                used: used as u64,
                limit: used as u64,
            })
        });
        Err(QueueFault::Capacity { limit: used }.into())
    }

    /// An idle worker takes an input when it can start at once. The current run of the lead then owns it.
    pub(super) fn admit_input(&mut self, target: MemberId) -> Result<(), ManagedFault> {
        let worker = worker_id(target)?;
        if self.members.available_for_input(worker) && !self.model_inputs.queued(target) {
            self.members.check_followup(worker)?;
            self.lead_join.record(target);
        }
        Ok(())
    }

    /// Start the next run of a settled worker with this message.
    pub(super) fn rest_input(
        &mut self,
        session: &super::JsonSession,
        (member, current): (MemberId, Generation),
        (message, stamp): (Message, &Stamp),
    ) -> Result<(), ManagedFault> {
        let input = session.hold_input(self.model_inputs.audit_reservations(member), message)?;
        hold(&mut self.model_inputs, (member, current, true), input, stamp)?;
        Ok(())
    }

    /// Start the next run of a settled worker for the input that its session has.
    pub(super) fn rest_nothing(&mut self, member: MemberId, stamp: &Stamp) -> Result<(), ManagedFault> {
        let current = self
            .members
            .generation(worker_id(member)?)
            .ok_or(RosterFault::UnknownWorker)?;
        if self.model_inputs.join_host(member, 0).is_none() {
            let task = Task {
                content: Content::Audited(Vec::new()),
                submitted: stamp.clone(),
            };
            self.model_inputs.accept_host((member, current, true), task, 0)?;
        }
        Ok(())
    }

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
        owner.check_pending_inputs(sender, stamp)?;
        let worker = worker_id(target)?;
        let worker_status = owner.members.status(worker).ok_or(RosterFault::UnknownWorker)?;
        if worker_status == Status::Closed || owner.members.is_closing(worker) {
            return Err(RosterFault::UnknownWorker.into());
        }
        owner.admit_input(target)?;
        let current = owner.members.generation(worker).ok_or(RosterFault::UnknownWorker)?;
        let prepared = owner.frame_message((sender, target), (Input::Text(input), Delivery::Quiet), &stamp.at)?;
        let submitted = stamp.clone();
        let content = Content::Deferred(Box::new(prepared));
        let available = completed(worker_status);
        if !interrupt {
            let generation = owner
                .model_inputs
                .accept((target, current, available), Task { content, submitted })?;
            owner.arm_input(target, generation)?;
            return self.start_inputs(stamp);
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
        // A worker can have a final answer awaiting observation. An interrupt
        // still replaces queued inputs, but cannot revoke that answer.
        let redirect = !available && !self.observations.get(&target).is_some_and(Option::is_some);
        if redirect {
            owner.redirects.check(target, current).map_err(WireFault::Run)?;
        }
        let discarded = owner.model_inputs.cancel_queued(target);
        let generation = owner
            .model_inputs
            .accept((target, current, available), Task { content, submitted })?;
        owner.arm_input(target, generation)?;
        if redirect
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
        self.start_inputs(stamp)
    }

    /// The runs that the new inputs start take their slots before the next call of a tool.
    pub(super) fn start_inputs(&mut self, stamp: &Stamp) -> Result<(), ManagedFault> {
        let ready = self.activate_model_inputs(Some(stamp))?;
        self.newly_ready.extend(ready);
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
        owner.admit_input(target)?;
        if matches!(delivery, Delivery::Wakeup) {
            owner.check_wake(target)?;
        }
        let current = owner.members.generation(worker).ok_or(RosterFault::UnknownWorker)?;
        let prepared = owner.frame_message((sender, target), (input, delivery), &stamp.at)?;
        let receipt = prepared.receipt();
        let session = self
            .sessions
            .get_mut(&target)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if !completed(status) {
            owner.late_mail(target, stamp)?;
            let observing = owner.timeline.observing();
            let record = owner.deliver_message(prepared, |message| session.inject_message(message))?;
            return Ok((receipt, observing.then(|| record.clone())));
        }
        owner.mailbox.check_prepared(&prepared)?;
        let reserved = owner.model_inputs.audit_reservations(target);
        let staged = prepared.stage(|message| {
            let input = session.hold_input(reserved, message)?;
            hold(
                &mut owner.model_inputs,
                (target, current, completed(status)),
                input,
                stamp,
            )?;
            Ok::<_, ManagedFault>(())
        })?;
        let record = owner.mailbox.publish(staged)?;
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
        let remaining_ms = None;
        let delivered = content.deliver(owner, (member, session));
        owner.members.redirect(worker, generation)?;
        owner.members.set_input_limit(worker, remaining_ms)?;
        if let Err(error) = delivered {
            let report = owner.fail_model_input((member, generation), error.to_string(), stamp)?;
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
            remaining_ms,
        });
        owner.ready(Some(stamp))
    }

    pub(in crate::run_engine::session::team_sessions) fn activate_model_inputs(
        &mut self,
        stamp: Option<&Stamp>,
    ) -> Result<Vec<MemberId>, ManagedFault> {
        let Some(owner) = self.managed.as_mut().filter(|owner| !owner.closing) else {
            return Ok(Vec::new());
        };
        let ready = owner.model_inputs.candidates().collect::<Vec<_>>();
        let mut activated = false;
        let mut failures = Vec::new();
        for target in ready {
            let id = worker_id(target)?;
            if !owner.members.available_for_input(id) || !owner.members.has_slot() {
                continue;
            }
            let generation = owner
                .model_inputs
                .next(target)
                .ok_or(WireFault::Run(Fault::CompletionOrder))?
                .0;
            let Task { content, submitted } = owner.model_inputs.start(target, generation)?;
            let session = self
                .sessions
                .get_mut(&target)
                .ok_or(WireFault::Run(Fault::CompletionOrder))?;
            let model_followup = matches!(content, Content::Deferred(_));
            let remaining = owner.activation_budget((target, model_followup), (&submitted, stamp));
            let delivery = content.deliver(owner, (target, session));
            let activation = owner.commit_followup((target, generation), model_followup, remaining)?;
            let record = match delivery {
                Ok(record) => record,
                Err(error) => {
                    let report = owner.fail_model_input((target, generation), error.to_string(), &submitted)?;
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
        let ready = if activated { owner.ready(stamp)? } else { Vec::new() };
        for (target, report, stamp) in failures {
            self.retire_input_report(target, Retirement::Settled(report), Some(&stamp))?;
        }
        Ok(ready)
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

/// Queue a host message for a settled worker. Messages that come before its run starts share that run.
fn hold(
    queue: &mut InputQueue<Task>,
    slot: (MemberId, Generation, bool),
    input: HeldInput,
    stamp: &Stamp,
) -> Result<(), QueueFault> {
    let bytes = input.reserved();
    if let Some(Task {
        content: Content::Audited(held),
        ..
    }) = queue.join_host(slot.0, bytes)
    {
        held.push(input);
        return Ok(());
    }
    let task = Task {
        content: Content::Audited(vec![input]),
        submitted: stamp.clone(),
    };
    queue.accept_host(slot, task, bytes).map(|_| ())
}

pub(super) fn completed(status: Status) -> bool {
    matches!(status, Status::Completed | Status::Failed)
}
