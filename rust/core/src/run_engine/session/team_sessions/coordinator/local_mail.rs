//! Resolve a local address and commit its quiet delivery inside the team handle.
use super::super::{
    JsonTeamSessions, TeamRun,
    mailbox::{Delivery, Input, OwnedReceipt, Receipt, Record},
};
use super::{ManagedFault, MemberId, RosterFault, followups::Activation, worker_id};
use super::{linked_transport::Request, messages::Sender};
use crate::run_engine::{
    Fault,
    session::{Stamp, managed_queue::Status},
    wire::{WireFault, decode, encode},
};
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Accepted<'a> {
    receipt: Receipt<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    event: Option<Event<'a>>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    wake_lead: bool,
}

#[derive(Serialize)]
struct Event<'a> {
    r#type: &'static str,
    message: &'a Record,
}

impl JsonTeamSessions {
    pub fn send_local_message(&mut self, input: &str) -> Result<String, ManagedFault> {
        let request: Request = decode(input)?;
        let owner = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if let Some(peer) = owner.hosted.lookup(&request.target) {
            return owner.begin_linked((request, peer));
        }
        let (sender, target) = (
            owner.host_message_sender(&request.from)?,
            owner.local_address(&request.target)?,
        );
        if request.delivery == Delivery::Wakeup && target != MemberId::LEAD && sender != Sender::Managed(target) {
            // A public wake of an idle worker is direct admission. Reject it
            // before committing a mailbox row if a reserved wave has priority.
            let id = worker_id(target)?;
            if owner.members.available_for_input(id) {
                let next = owner
                    .members
                    .generation(id)
                    .and_then(super::Generation::checked_next)
                    .ok_or(WireFault::Run(Fault::IdExhausted))?;
                owner.members.plan_followup(
                    id,
                    crate::run_engine::session::managed_queue::AdmissionKind::Direct,
                    next,
                )?;
            }
            return self.queue_host_wakeup((sender, target), request.message, &request.stamp);
        }
        let result =
            self.0
                .deliver_local_message((sender, target), (request.message, request.delivery), &request.stamp)?;
        Ok(encode(&result)?)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WakeAccepted<'a> {
    receipt: OwnedReceipt,
    #[serde(skip_serializing_if = "Option::is_none")]
    event: Option<Event<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    activations: Vec<Activation>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    ready: Vec<MemberId>,
}

impl JsonTeamSessions {
    fn queue_host_wakeup(
        &mut self,
        participants: (Sender, MemberId),
        message: Input,
        stamp: &Stamp,
    ) -> Result<String, ManagedFault> {
        let (receipt, record) = self
            .0
            .accept_audited_input(participants, (message, Delivery::Wakeup), stamp)?;
        let ready = self.0.activate_model_inputs()?;
        Ok(encode(&WakeAccepted {
            receipt,
            event: record.as_ref().map(|message| Event {
                r#type: "message-accepted",
                message,
            }),
            activations: std::mem::take(&mut self.0.activations),
            ready,
        })?)
    }
}

impl super::Coordinator {
    pub(super) fn host_message_sender(&self, address: &str) -> Result<Sender, ManagedFault> {
        if let Some(local) = self.address(address) {
            return Ok(Sender::Managed(local));
        }
        let peer = self
            .hosted
            .lookup(address)
            .filter(|&id| self.hosted.get(id).is_some_and(|row| !row.remote()));
        peer.map(Sender::Attached).ok_or_else(|| unknown_member(address))
    }

    fn local_address(&self, address: &str) -> Result<MemberId, ManagedFault> {
        self.address(address).ok_or_else(|| unknown_member(address))
    }
}

impl TeamRun {
    fn deliver_local_message(
        &mut self,
        (sender, target): (Sender, MemberId),
        (message, delivery): (Input, Delivery),
        stamp: &Stamp,
    ) -> Result<Accepted<'_>, ManagedFault> {
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if sender == Sender::Managed(target) {
            return Err(ManagedFault::Argument {
                code: "TEAM_INVALID_MESSAGE",
                message: "an A2A member cannot message itself".into(),
            });
        }
        if owner.closing {
            return Err(WireFault::Run(Fault::Finished).into());
        }
        if target != MemberId::LEAD && owner.members.status(worker_id(target)?) == Some(Status::Closed) {
            return Err(RosterFault::UnknownWorker.into());
        }
        let waking_lead = delivery == Delivery::Wakeup && target == MemberId::LEAD;
        let delivery = owner.frame_message((sender, target), (message, delivery), &stamp.at)?;
        let session = self
            .sessions
            .get_mut(&target)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        owner.deliver_message(delivery, |message| session.inject_message(message))?;
        let wake_lead = waking_lead && session.active.is_none() && !owner.lead_join.active();
        owner.lead_wake_pending |= waking_lead && !wake_lead;
        let observing = owner.timeline.observing();
        let message = owner
            .mailbox
            .last_accepted()
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        Ok(Accepted {
            receipt: message.receipt(),
            event: observing.then_some(Event {
                r#type: "message-accepted",
                message,
            }),
            wake_lead,
        })
    }
}

impl TeamRun {
    pub(in crate::run_engine::session::team_sessions) fn model_local_message(
        &mut self,
        (sender, target): (MemberId, &str),
        (message, delivery, wake_worker): (Input, Delivery, bool),
        stamp: &Stamp,
    ) -> Result<serde_json::Value, ManagedFault> {
        let owner = self.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let target = owner.local_address(target)?;
        // Held members have no running turn. Deliver queued context to their first
        // model request instead of scheduling a second worker generation.
        if sender != target
            && target != MemberId::LEAD
            && (wake_worker || delivery == Delivery::Wakeup)
            && !(owner.collaboration.is_some()
                && owner.members.status(worker_id(target)?) == Some(Status::Pending)
                && self.sessions.contains_key(&target))
        {
            let (receipt, record) = self.accept_audited_input((sender.into(), target), (message, delivery), stamp)?;
            if let Some(record) = record
                && let Some(owner) = self.managed.as_mut()
            {
                owner.timeline.message_accepted(record);
            }
            return serde_json::to_value(receipt).map_err(|error| WireFault::Output(error).into());
        }
        let Accepted {
            receipt,
            event,
            wake_lead,
        } = self.deliver_local_message((sender.into(), target), (message, delivery), stamp)?;
        let receipt = serde_json::to_value(receipt).map_err(WireFault::Output)?;
        let record = event.map(|event| event.message.clone());
        self.wake_lead |= wake_lead;
        if let Some(record) = record
            && let Some(owner) = self.managed.as_mut()
        {
            owner.timeline.message_accepted(record);
        }
        Ok(receipt)
    }
}

fn unknown_member(address: &str) -> ManagedFault {
    ManagedFault::Argument {
        code: "TEAM_UNKNOWN_MEMBER",
        message: format!("unknown A2A member '{address}'"),
    }
}
