//! Reserve the mailbox and serialize linked sends without keeping a host promise in Rust.
mod errors;
mod settlement;
pub(in crate::run_engine::session::team_sessions) mod typed;
use super::super::{
    JsonTeamSessions,
    mailbox::{Address, Delivery, Input, LinkedInput, Prepared, Record, Reservation},
};
use super::{
    Coordinator, Fault, ManagedFault, TeamRun, WireFault, decode, encode,
    hosted_peers::{Kind, Local, Metadata, PeerId, Rejection, Remote},
    linked_delivery::{self, SendId},
    messages::Sender,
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

/// A message of the host. Its fields have the right types.
pub(super) struct Request {
    pub(super) sender: Sender,
    pub(super) target: String,
    pub(super) message: Input,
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
    Acknowledged,
    Injected,
    Threw,
    Cancelled,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Completion<T = Box<RawValue>> {
    peer: PeerId,
    id: SendId,
    kind: ResultKind,
    stamp: Option<Stamp>,
    #[serde(default)]
    started: bool,
    result: Option<T>,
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
        self.0.coordinator()?.encoded_peer(metadata, Kind::Remote(transport))
    }

    pub fn attach_peer(&mut self, input: &str) -> Result<String, ManagedFault> {
        let Attach { metadata, session } = decode(input)?;
        self.0.coordinator()?.encoded_peer(metadata, Kind::Local(session))
    }

    pub fn unlink_peer(&mut self, id: u32, running: bool) -> Result<String, ManagedFault> {
        let id = PeerId::from_wire(id).ok_or(WireFault::Run(Fault::InvalidConfig))?;
        Ok(encode(&self.drop_peer(id, running)?)?)
    }

    fn drop_peer(&mut self, id: PeerId, running: bool) -> Result<Vec<SendId>, ManagedFault> {
        let owner = self.0.coordinator()?;
        let Some(peer) = owner.hosted.get(id) else {
            return Ok(Vec::new());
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
        Ok(retired)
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
        if matches!(receipt.kind, ResultKind::Acknowledged) {
            return Ok(encode(&owner.confirm_linked(receipt.peer, receipt.id)?)?);
        }
        let mut publication = owner.complete_linked(receipt)?;
        if let Some(row) = &mut publication
            && row.completion == Settlement::Acknowledge
        {
            row.accepted = None;
        }
        Ok(encode(&publication)?)
    }
}

impl TeamRun {
    pub(in crate::run_engine::session::team_sessions) fn coordinator(
        &mut self,
    ) -> Result<&mut Coordinator, ManagedFault> {
        self.managed
            .as_mut()
            .filter(|owner| !owner.closing)
            .ok_or_else(|| WireFault::Run(Fault::Finished).into())
    }
}

impl Coordinator {
    fn encoded_peer(&mut self, metadata: Metadata, kind: Kind) -> Result<String, ManagedFault> {
        let id = self.add_peer(metadata, kind)?;
        let peer = self.hosted.get(id).ok_or(WireFault::Run(Fault::InvalidConfig))?;
        Ok(encode(&(id, peer.view(None)))?)
    }

    fn add_peer(&mut self, metadata: Metadata, kind: Kind) -> Result<PeerId, ManagedFault> {
        let name = metadata.name.clone();
        let taken = self.address(&name).is_some();
        let (reserved, limit) = self.places();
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
            .map_err(|error| match error {
                Rejection::Capacity => self.no_place(),
                Rejection::Lead => argument(
                    "TEAM_INVALID_MEMBER",
                    format!("A2A team '{}' already has a lead", self.identity.team_id),
                ),
                error => rejection(name, error),
            })?;
        self.catalog_disclosed = true;
        Ok(id)
    }

    pub(super) fn begin_linked(&mut self, input: (Request, PeerId)) -> Result<String, ManagedFault> {
        Ok(encode(&self.reserve_link(input)?)?)
    }

    fn reserve_link(&mut self, (request, peer): (Request, PeerId)) -> Result<Started<'_>, ManagedFault> {
        if self.closing {
            return Err(WireFault::Run(Fault::Finished).into());
        }
        let envelope = self.identity.allocate()?;
        let local = self.identity.allocate()?;
        let target = self.hosted.get(peer).ok_or_else(|| unknown(&request.target))?;
        let remote = target.remote();
        let sender = self.sender_address(request.sender)?;
        let frame = Record::frame(
            (&self.identity.team_id, envelope, local, &request.stamp.at),
            (
                sender,
                Address {
                    name: &target.metadata.name,
                    agent: target.metadata.agent_id.as_deref().unwrap_or_default(),
                },
            ),
            (request.message, request.delivery, self.limits.message_bytes),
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
        Ok(Started {
            kind: "linked",
            send_id: id,
            peer,
            ready: ready.then(|| linked_effect(&self.linked_sends, peer)).flatten(),
            timeout_ms: self.delivery.operation_timeout_ms,
        })
    }

    fn reserve_host_delivery(&mut self, frame: Prepared, remote: bool) -> Result<Reservation, ManagedFault> {
        if remote {
            self.mailbox
                .reserve_linked(frame, self.delivery.max_linked_result_bytes)
        } else {
            self.mailbox.reserve_attached(frame)
        }
        .map_err(|fault| match fault {
            super::super::mailbox::Fault::MailboxLimit(crate::interop::MailboxLimit::Messages, _) => {
                linked_mailbox_limit(self.delivery.max_messages, "message")
            }
            super::super::mailbox::Fault::MailboxLimit(crate::interop::MailboxLimit::Bytes, _) => {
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

    fn complete_linked<T: Into<super::super::mailbox::Reply>>(
        &mut self,
        completion: Completion<T>,
    ) -> Result<Option<Finished<'_>>, ManagedFault> {
        let (peer, id, kind) = (completion.peer, completion.id, completion.kind);
        let (started, result) = (completion.started, completion.result);
        let Some((lease, active)) = self.collect_delivery((peer, id), (&kind, result.is_some()))? else {
            return Ok(None);
        };
        let Some(member) = self.hosted.get_mut(peer) else {
            return Err(WireFault::Run(Fault::CompletionOrder).into());
        };
        let first = member.outcome.is_none();
        // A queued cancellation is not a failure of the active transport.
        let cancelled = !started && matches!(kind, ResultKind::Cancelled);
        let mut error = completion.error.filter(|_| !cancelled);
        let mut wake = None;
        let returned = matches!(kind, ResultKind::Returned);
        let accepted = match result {
            Some(result) => match self.mailbox.stage_linked(lease, result) {
                Ok((delivery, outcome)) => {
                    member.outcome = Some(HostOutcome::remote(
                        outcome.succeeded,
                        Some(outcome.text),
                        outcome.state,
                    ));
                    member.transport_error = None;
                    Some(self.confirmations.entry((peer, id)).or_insert(delivery).record())
                }
                Err(fault) => {
                    error = Some(ManagedFault::from(fault).to_string());
                    None
                }
            },
            None if matches!(kind, ResultKind::Injected) => {
                let (message, wakeup) = self.mailbox.accept_attached(lease)?;
                if wakeup {
                    wake = member.request_wake(id).map(|id| Wake::new(peer, id));
                }
                self.timeline.record();
                Some(message)
            }
            None => {
                self.mailbox.cancel_linked(lease);
                None
            }
        };
        if active && let Some(error) = &error {
            member.outcome = Some(HostOutcome::remote(false, None, Some(error.clone())));
            member.transport_error = Some(error.clone());
        }
        if first && let (Some(stamp), Some(outcome)) = (completion.stamp, &member.outcome) {
            self.timeline
                .remote_settled(&member.metadata.name, outcome.status(), &stamp);
        }
        let ready = active.then(|| linked_effect(&self.linked_sends, peer)).flatten();
        Ok(Some(settlement::finish(
            (started, returned),
            (accepted, error),
            self.closing,
            (wake, ready),
        )))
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
            crate::team::linked::PENDING_LIMIT.0,
            crate::team::linked::PENDING_LIMIT.1.into(),
        ),
    }
}
