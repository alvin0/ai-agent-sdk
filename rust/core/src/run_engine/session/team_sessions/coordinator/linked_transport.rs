//! Reserve the mailbox and serialize linked sends without keeping a host promise in Rust.
mod errors;
mod settlement;
use super::super::{
    JsonTeamSessions,
    mailbox::{Address, Delivery, Input, LinkedInput, Prepared, Record, Reservation},
};
use super::{
    Coordinator, Fault, ManagedFault, TeamRun, WireFault, decode, encode,
    hosted_peers::{Kind, Local, Metadata, PeerId, Rejection, Remote},
    linked_delivery::{self, SendId},
};
use crate::model::Message;
use crate::run_engine::session::{Stamp, host_member_outcome::HostOutcome};
use errors::{argument, linked_mailbox_limit, rejection, unknown};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use settlement::Settlement;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Link {
    metadata: Metadata,
    transport: Remote,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Attach {
    metadata: Metadata,
    session: Local,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Request {
    pub(super) from: String,
    pub(super) target: String,
    pub(super) message: Input,
    #[serde(default)]
    pub(super) delivery: Delivery,
    pub(super) stamp: Stamp,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Send<'a> {
    id: SendId,
    peer: PeerId,
    #[serde(flatten)]
    effect: HostDelivery<'a>,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum HostDelivery<'a> {
    Linked { input: LinkedInput<'a> },
    Attached { message: &'a Message },
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Wake {
    peer: PeerId,
    id: SendId,
    /// The run of this wake starts, so it also answers the wake that waits.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    absorb: bool,
}

impl Wake {
    const fn new(peer: PeerId, id: SendId) -> Self {
        Self {
            peer,
            id,
            absorb: false,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Started<'a> {
    kind: &'static str,
    send_id: SendId,
    peer: PeerId,
    timeout_ms: Option<u32>,
    ready: Option<Send<'a>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
enum ResultKind {
    Returned,
    Injected,
    Threw,
    Cancelled,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Completion {
    peer: PeerId,
    id: SendId,
    kind: ResultKind,
    #[serde(default)]
    started: bool,
    result: Option<Box<RawValue>>,
    error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Finished<'a> {
    completion: Settlement,
    event: Option<&'static str>,
    accepted: Option<&'a Record>,
    ready: Option<Send<'a>>,
    wake: Option<Wake>,
    error: Option<String>,
}

impl JsonTeamSessions {
    pub fn link_peer(&mut self, input: &str) -> Result<String, ManagedFault> {
        let Link { metadata, transport } = decode(input)?;
        self.0.coordinator()?.add_peer(metadata, Kind::Remote(transport))
    }

    pub fn attach_peer(&mut self, input: &str) -> Result<String, ManagedFault> {
        let Attach { metadata, session } = decode(input)?;
        self.0.coordinator()?.add_peer(metadata, Kind::Local(session))
    }

    pub fn unlink_peer(&mut self, id: u32, running: bool) -> Result<String, ManagedFault> {
        let id = PeerId::from_wire(id).ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let owner = self.0.coordinator()?;
        let Some(peer) = owner.hosted.get(id) else {
            return Ok("[]".into());
        };
        let name = peer.metadata.name.clone();
        owner
            .hosted
            .detach(id, running)
            .map_err(|error| rejection(name, error))?;
        let mut retired = Vec::new();
        for (id, send) in owner.linked_sends.detach(id) {
            owner.mailbox.cancel_linked(send);
            retired.push(id);
        }
        Ok(encode(&retired)?)
    }

    pub fn finish_peer_wake(&mut self, input: &str) -> Result<String, ManagedFault> {
        let Wake { peer, id, absorb } = decode(input)?;
        let next = self
            .0
            .managed
            .as_mut()
            .filter(|owner| !owner.closing)
            .and_then(|owner| owner.hosted.get_mut(peer))
            .and_then(|member| member.finish_wake(id, absorb))
            .map(|id| Wake::new(peer, id));
        Ok(encode(&next)?)
    }

    pub fn finish_linked_send(&mut self, input: &str) -> Result<String, ManagedFault> {
        let receipt: Completion = decode(input)?;
        let Some(owner) = self.0.managed.as_mut() else {
            return Ok("null".into());
        };
        owner.complete_linked(receipt)
    }
}

impl TeamRun {
    fn coordinator(&mut self) -> Result<&mut Coordinator, ManagedFault> {
        self.managed
            .as_mut()
            .filter(|owner| !owner.closing)
            .ok_or_else(|| WireFault::Run(Fault::Finished).into())
    }
}

impl Coordinator {
    fn add_peer(&mut self, metadata: Metadata, kind: Kind) -> Result<String, ManagedFault> {
        let name = metadata.name.clone();
        let taken = self.address(&name).is_some();
        let (active, capacity) = self.members.observed_capacity();
        let reserved = active.saturating_add(1);
        let limit = self.delivery.max_members.map_or_else(
            || capacity.saturating_add(1),
            |count| usize::try_from(count).unwrap_or(usize::MAX),
        );
        let id = self
            .hosted
            .admit(
                (metadata, kind),
                (
                    taken,
                    reserved,
                    limit,
                    usize::try_from(self.delivery.max_metadata_bytes).unwrap_or(usize::MAX),
                ),
            )
            .map_err(|error| rejection(name, error))?;
        let peer = self.hosted.get(id).ok_or(WireFault::Run(Fault::InvalidConfig))?;
        self.catalog_disclosed |= !peer.remote();
        Ok(encode(&(id, peer.view(None)))?)
    }

    pub(super) fn begin_linked(&mut self, (request, peer): (Request, PeerId)) -> Result<String, ManagedFault> {
        if self.closing {
            return Err(WireFault::Run(Fault::Finished).into());
        }
        if request.from == request.target {
            return Err(argument(
                "TEAM_INVALID_MESSAGE",
                "an A2A member cannot message itself".into(),
            ));
        }
        let envelope = self.identity.allocate()?;
        let local = self.identity.allocate()?;
        let target = self.hosted.get(peer).ok_or_else(|| unknown(&request.target))?;
        let remote = target.remote();
        if remote && request.delivery == Delivery::Quiet {
            return Err(argument(
                "TEAM_INVALID_MESSAGE",
                format!(
                    "remote A2A member '{}' cannot accept quiet injection; use followup_task or delivery 'wakeup'",
                    request.target
                ),
            ));
        }
        let sender = self.sender_address(self.host_message_sender(&request.from)?)?;
        let frame = Record::frame(
            (&self.identity.team_id, envelope, local, &request.stamp.at),
            (
                sender,
                Address {
                    name: &target.metadata.name,
                    agent: &target.metadata.agent_id,
                },
            ),
            (request.message, request.delivery, self.message_byte_limit),
        )?;
        let limit = usize::try_from(self.delivery.max_messages).unwrap_or(usize::MAX);
        let id = self.linked_sends.authorize(peer, limit).map_err(|fault| {
            if fault == linked_delivery::Fault::PendingLimit {
                linked_mailbox_limit(self.delivery.max_messages, "message")
            } else {
                send_fault(fault)
            }
        })?;
        let lease = self.reserve_host_delivery(frame, remote)?;
        let ready = self.linked_sends.submit(peer, id, lease);
        Ok(encode(&Started {
            kind: "linked",
            send_id: id,
            peer,
            ready: ready.then(|| linked_effect(&self.linked_sends, peer)).flatten(),
            timeout_ms: self.delivery.operation_timeout_ms,
        })?)
    }

    fn reserve_host_delivery(&mut self, frame: Prepared, remote: bool) -> Result<Reservation, ManagedFault> {
        if remote {
            self.mailbox
                .reserve_linked(frame, self.delivery.max_linked_result_bytes)
        } else {
            self.mailbox.reserve_attached(frame)
        }
        .map_err(|fault| match fault {
            super::super::mailbox::Fault::MailboxLimit(crate::interop::MailboxLimit::Messages) => {
                linked_mailbox_limit(self.delivery.max_messages, "message")
            }
            super::super::mailbox::Fault::MailboxLimit(crate::interop::MailboxLimit::Bytes) => {
                linked_mailbox_limit(self.delivery.max_mailbox_bytes, "byte")
            }
            other => other.into(),
        })
    }

    fn collect_delivery(
        &mut self,
        (peer, id): (PeerId, SendId),
        (kind, has_result): (&ResultKind, bool),
    ) -> Result<Option<(Reservation, bool)>, ManagedFault> {
        if matches!(kind, ResultKind::Returned) != has_result {
            return Err(WireFault::Run(Fault::CompletionKind).into());
        }
        let active = self.linked_sends.active(peer).is_some_and(|(active, _)| active == id);
        let lease = match kind {
            ResultKind::Cancelled => self.linked_sends.cancel(peer, id),
            _ => self.linked_sends.complete(peer, id).map_err(send_fault)?,
        };
        Ok(lease.map(|lease| (lease, active)))
    }

    fn complete_linked(&mut self, completion: Completion) -> Result<String, ManagedFault> {
        let Completion {
            peer,
            id,
            kind,
            started,
            result,
            error,
        } = completion;
        let Some((lease, active)) = self.collect_delivery((peer, id), (&kind, result.is_some()))? else {
            return Ok("null".into());
        };
        let member = self
            .hosted
            .get_mut(peer)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        // A queued cancellation is not a failure of the active transport.
        let mut error = error.filter(|_| started || !matches!(kind, ResultKind::Cancelled));
        let mut wake = None;
        let returned = matches!(kind, ResultKind::Returned);
        let accepted = match (kind, result) {
            (ResultKind::Returned, Some(result)) => match self.mailbox.accept_linked(lease, result) {
                Ok((record, outcome)) => {
                    member.outcome = Some(HostOutcome::remote(
                        outcome.succeeded,
                        Some(outcome.text),
                        outcome.state,
                    ));
                    member.transport_error = None;
                    self.timeline.record();
                    Some(record)
                }
                Err(fault) => {
                    error = Some(ManagedFault::from(fault).to_string());
                    None
                }
            },
            (ResultKind::Injected, None) => {
                let (message, wakeup) = self.mailbox.accept_attached(lease)?;
                if wakeup {
                    wake = member.request_wake(id).map(|id| Wake::new(peer, id));
                }
                self.timeline.record();
                Some(message)
            }
            (ResultKind::Threw | ResultKind::Cancelled, None) => {
                self.mailbox.cancel_linked(lease);
                None
            }
            _ => {
                self.mailbox.cancel_linked(lease);
                return Err(WireFault::Run(Fault::CompletionKind).into());
            }
        };
        if active && let Some(error) = &error {
            member.outcome = Some(HostOutcome::remote(false, None, Some(error.clone())));
            member.transport_error = Some(error.clone());
        }
        let ready = active.then(|| linked_effect(&self.linked_sends, peer)).flatten();
        settlement::finish((started, returned), (accepted, error), self.closing, (wake, ready))
    }
}

fn linked_effect(sends: &linked_delivery::Sends<super::super::mailbox::Reservation>, peer: PeerId) -> Option<Send<'_>> {
    sends.active(peer).map(|(id, lease)| {
        let effect = lease.attached().map_or_else(
            || HostDelivery::Linked { input: lease.input() },
            |(message, _)| HostDelivery::Attached { message },
        );
        Send { id, peer, effect }
    })
}

fn send_fault(fault: linked_delivery::Fault) -> ManagedFault {
    match fault {
        linked_delivery::Fault::Exhausted => WireFault::Run(Fault::IdExhausted).into(),
        linked_delivery::Fault::OutOfOrder => WireFault::Run(Fault::CompletionOrder).into(),
        linked_delivery::Fault::PendingLimit => argument(
            "TEAM_REMOTE_PENDING_LIMIT",
            "Remote member has too many unsettled sends".into(),
        ),
    }
}
