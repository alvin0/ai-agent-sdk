//! Resolve a local address and commit its quiet delivery inside the team handle.
use super::super::{
    JsonTeamSessions, TeamRun,
    mailbox::{Delivery, Input, OwnedReceipt},
    timeline::WakeReason,
};
use super::{ManagedFault, MemberId, RosterFault, followups::Activation, worker_id};
use super::{host_send::Address, messages::Sender};
use crate::run_engine::{
    Fault,
    session::{Stamp, managed_queue::Status},
    wire::{WireFault, encode},
};
use serde::Serialize;

/// The answer to the host for a message that has arrived.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Accepted {
    pub(super) receipt: OwnedReceipt,
    #[serde(skip_serializing_if = "Option::is_none")]
    timeline: Option<Box<serde_json::value::RawValue>>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    wake_lead: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    activations: Vec<Activation>,
    #[serde(rename = "wakeTimers", skip_serializing_if = "Vec::is_empty")]
    wake_timers: Vec<super::wake_deadlines::WakeTimer>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) ready: Vec<MemberId>,
}

impl JsonTeamSessions {
    pub fn send_local_message(&mut self, input: &str) -> Result<String, ManagedFault> {
        let (request, target) = match self.host_request(input) {
            Ok(request) => request,
            Err(refusal) => return refusal.answer(),
        };
        let owner = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let target = match target {
            Address::Local(target) => target,
            Address::Linked(peer) => return owner.begin_linked((request, peer)),
        };
        let mut value = self.commit_message(
            (request.sender, target),
            (request.message, request.delivery),
            &request.stamp,
        )?;
        if let Some(owner) = self.0.managed.as_mut() {
            value.wake_timers = owner.take_timers();
        }
        Ok(encode(&value)?)
    }

    /// A wake targets a generation. A quiet message updates its journal directly.
    pub(super) fn commit_message(
        &mut self,
        (sender, target): (Sender, MemberId),
        (message, delivery): (Input, Delivery),
        stamp: &Stamp,
    ) -> Result<Accepted, ManagedFault> {
        if delivery == Delivery::Wakeup && target != MemberId::LEAD {
            return self.queue_host_wakeup((sender, target), message, stamp);
        }
        let (receipt, wake_lead) = self
            .0
            .deliver_local_message((sender, target), (message, delivery), stamp)?;
        self.accepted(receipt, wake_lead, Vec::new())
    }

    fn accepted(
        &mut self,
        receipt: OwnedReceipt,
        wake_lead: bool,
        ready: Vec<MemberId>,
    ) -> Result<Accepted, ManagedFault> {
        let owner = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        Ok(Accepted {
            receipt,
            timeline: owner.take_timeline()?,
            wake_timers: Vec::new(),
            wake_lead,
            activations: std::mem::take(&mut self.0.activations),
            ready,
        })
    }

    fn queue_host_wakeup(
        &mut self,
        participants: (Sender, MemberId),
        message: Input,
        stamp: &Stamp,
    ) -> Result<Accepted, ManagedFault> {
        let (receipt, record) = self
            .0
            .accept_audited_input(participants, (message, Delivery::Wakeup), stamp)?;
        if let Some(record) = record
            && let Some(owner) = self.0.managed.as_mut()
        {
            owner.timeline.message_accepted(record);
        }
        let ready = self.0.activate_model_inputs(Some(stamp))?;
        self.accepted(receipt, false, ready)
    }
}

impl super::Coordinator {
    pub(super) fn host_message_sender(&self, address: &str) -> Result<Sender, ManagedFault> {
        if let Some(local) = self.address(address) {
            return Ok(Sender::Managed(local));
        }
        let peer = self
            .peers
            .hosted
            .lookup(address)
            .filter(|&id| self.peers.hosted.get(id).is_some_and(|row| !row.remote()));
        peer.map(Sender::Attached).ok_or_else(|| ManagedFault::Argument {
            code: "TEAM_UNKNOWN_MEMBER",
            message: format!("unknown local A2A member '{address}'"),
        })
    }

    fn local_address(&self, address: &str) -> Result<MemberId, ManagedFault> {
        self.address(address).ok_or_else(|| unknown_member(address))
    }
}

impl TeamRun {
    /// Give an idle or running member the message now. The flag tells the host to wake the lead.
    fn deliver_local_message(
        &mut self,
        (sender, target): (Sender, MemberId),
        (message, delivery): (Input, Delivery),
        stamp: &Stamp,
    ) -> Result<(OwnedReceipt, bool), ManagedFault> {
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if sender == Sender::Managed(target) {
            return Err(message_to_itself());
        }
        if owner.closing {
            return Err(WireFault::Run(Fault::Finished).into());
        }
        if target != MemberId::LEAD && owner.members.status(worker_id(target)?) == Some(Status::Closed) {
            return Err(RosterFault::UnknownWorker.into());
        }
        let waking_lead = delivery == Delivery::Wakeup && target == MemberId::LEAD;
        let delivery = owner.frame_message((sender, target), (message, delivery), &stamp.at)?;
        let receipt = delivery.receipt();
        let session = self
            .sessions
            .get_mut(&target)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let record = owner.deliver_message(delivery, |message| session.inject_message(message))?;
        let record = record.clone();
        let idle = session.active.is_none();
        // A join wakes the lead itself after the last worker.
        let wake_lead = waking_lead && idle && (!owner.lead_join.active() || owner.members.has_unsettled());
        owner.lead_wake_pending |= waking_lead && !wake_lead;
        owner.lead_run.owed |= waking_lead && idle;
        owner.lead_run.messaged |= waking_lead && !idle;
        if waking_lead {
            owner.wait_for_lead(stamp)?;
            owner.timeline.wake(WakeReason::Message, stamp);
        }
        if owner.timeline.observing() {
            owner.timeline.message_accepted(record);
        }
        Ok((receipt, wake_lead))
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
        if sender != target && target != MemberId::LEAD && (wake_worker || delivery == Delivery::Wakeup) {
            let (receipt, record) = self.accept_audited_input((sender.into(), target), (message, delivery), stamp)?;
            if let Some(record) = record
                && let Some(owner) = self.managed.as_mut()
            {
                owner.timeline.message_accepted(record);
            }
            self.start_inputs(stamp)?;
            return serde_json::to_value(receipt).map_err(|error| WireFault::Output(error).into());
        }
        let (receipt, wake_lead) = self.deliver_local_message((sender.into(), target), (message, delivery), stamp)?;
        self.wake_lead |= wake_lead;
        serde_json::to_value(receipt).map_err(|error| WireFault::Output(error).into())
    }
}

pub(super) fn message_to_itself() -> ManagedFault {
    ManagedFault::Argument {
        code: "TEAM_INVALID_MESSAGE",
        message: "an A2A member cannot message itself".into(),
    }
}

pub(super) fn unknown_member(address: &str) -> ManagedFault {
    ManagedFault::Argument {
        code: "TEAM_UNKNOWN_MEMBER",
        message: format!("unknown A2A member '{address}'"),
    }
}
