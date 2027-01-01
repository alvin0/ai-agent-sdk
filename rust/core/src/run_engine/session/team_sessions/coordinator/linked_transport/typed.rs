//! Bind live transports by id. The mailbox admits, meters and settles their operations.
use super::super::super::resident::{
    AgentMessageRecord, AgentTeamEvent, LinkedAgentResult, PeerDescription, SendAgentMessageResult,
};
use super::{
    Completion, Coordinator, Finished, HostDelivery, JsonTeamSessions, Kind, ManagedFault, Metadata, PeerId, Remote,
    Request, ResultKind, Send, SendId, Stamp, unknown,
};
use crate::run_engine::agent::Error;
use std::time::Duration;

/// Opaque capability for one link, invalid after unlink even if its name is reused.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct LinkId(pub(super) PeerId);
impl LinkId {
    pub(in crate::run_engine::session::team_sessions) fn number(self) -> u32 {
        self.0.number()
    }
}

/// Identity of one queued or active send on this transport.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct LinkedSendId(LinkId, SendId);

impl LinkedSendId {
    /// Address the live transport associated with this operation.
    pub fn link(self) -> LinkId {
        self.0
    }
}

/// The next delivery for one linked peer.
pub struct LinkedWork {
    /// Identity to return on completion.
    pub id: LinkedSendId,
    /// Address of the linked member.
    pub target: String,
    /// Author of this message.
    pub sender: String,
    /// Stable identity of the author.
    pub sender_agent_id: String,
    /// Conversation group that issued this send.
    pub team_id: String,
    /// Id used in the team header.
    pub message_id: String,
    /// Header followed by the caller's message.
    pub content: Vec<crate::model::ContentBlock>,
}

/// A mailbox reservation. The timer includes the wait for earlier work.
pub struct LinkedReservation {
    /// Ticket for cancellation or completion.
    pub id: LinkedSendId,
    /// No deadline by default.
    pub timeout: Option<Duration>,
    /// An idle transport starts immediately, a busy one waits for the previous receipt.
    pub ready: Option<LinkedWork>,
}

/// A completed send can release its successor even on failure.
pub struct LinkedSettlement {
    /// Response to the originating caller.
    pub result: Result<SendAgentMessageResult, Error>,
    /// Member run end or failure. A queued cancellation publishes neither.
    pub event: Option<AgentTeamEvent>,
    /// Confirm successful transport delivery after releasing the next send.
    pub acknowledge: bool,
    /// Next delivery, if any.
    pub ready: Option<LinkedWork>,
}

impl Send<'_> {
    fn work(self, name: &str) -> Option<LinkedWork> {
        let HostDelivery::Linked { input } = self.effect else {
            return None;
        };
        Some(LinkedWork {
            id: LinkedSendId(LinkId(self.peer), self.id),
            target: name.to_owned(),
            team_id: input.team_id.into(),
            message_id: input.message_id.into(),
            sender: input.sender.into(),
            sender_agent_id: input.sender_agent_id.into(),
            content: input.content.to_vec(),
        })
    }
}

impl Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn link_busy(&self, name: &str) -> Option<bool> {
        self.peers.link_named(name).map(|id| self.peers.busy(id))
    }

    pub(in crate::run_engine::session::team_sessions) fn link_named(&self, name: &str) -> Option<LinkId> {
        self.peers.link_named(name)
    }

    pub(in crate::run_engine::session::team_sessions::coordinator) fn enqueue(
        &mut self,
        request: Request,
        id: PeerId,
    ) -> Result<LinkedReservation, ManagedFault> {
        let name = request.target.clone();
        let start = self.reserve_link((request, id))?;
        Ok(start.reservation(&name))
    }

    pub(in crate::run_engine::session::team_sessions) fn peer_view(
        &self,
        id: LinkId,
    ) -> Result<LinkedAgentMember, ManagedFault> {
        self.peers.peer_view(id)
    }
}
impl super::Started<'_> {
    pub(super) fn reservation(self, name: &str) -> LinkedReservation {
        LinkedReservation {
            id: LinkedSendId(LinkId(self.peer), self.send_id),
            ready: self.ready.and_then(|send| send.work(name)),
            timeout: self.timeout_ms.map(|ms| Duration::from_millis(u64::from(ms))),
        }
    }
}
impl super::Peers {
    pub(in crate::run_engine::session::team_sessions) fn link_named(&self, name: &str) -> Option<LinkId> {
        self.hosted.lookup(name).map(LinkId)
    }
    pub(in crate::run_engine::session::team_sessions) fn peer_view(
        &self,
        id: LinkId,
    ) -> Result<LinkedAgentMember, ManagedFault> {
        let peer = self.hosted.get(id.0).ok_or_else(|| unknown("detached"))?;
        let view = peer.view(Some(self.peer_busy(id.0)));
        Ok(LinkedAgentMember {
            name: peer.metadata.name.clone(),
            agent_id: peer.metadata.agent_id.clone().unwrap_or_default(),
            description: peer.metadata.description.clone(),
            protocol: view.protocol.unwrap_or("unknown").to_owned(),
            status: view.status,
            outcome: peer.outcome.as_ref().and_then(|value| value.linked()),
            error: peer.transport_error.clone(),
        })
    }
}
impl Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn link(
        &mut self,
        description: PeerDescription,
        stamp: Stamp,
    ) -> Result<(LinkId, LinkedAgentMember), ManagedFault> {
        let (metadata, kind) = description.parts(stamp);
        let id = LinkId(self.add_peer(metadata, kind)?);
        Ok((id, self.peer_view(id)?))
    }
}
impl PeerDescription {
    pub(super) fn parts(self, stamp: Stamp) -> (Metadata, Kind) {
        let description = self;
        let metadata = Metadata {
            name: description.name,
            agent_id: Some(description.agent_id),
            attached_at: Some(stamp.at),
            previous: false,
            description: description.description,
        };
        let kind = Kind::Remote(Remote {
            protocol: Some(description.protocol),
        });
        (metadata, kind)
    }
}

impl JsonTeamSessions {
    pub(in crate::run_engine::session::team_sessions) fn unlink(&mut self, id: LinkId) -> Result<(), ManagedFault> {
        self.0.coordinator()?.channel().unlink(id)?;
        Ok(())
    }
}

/// Remote task result retained for a member. A transport failure has no text.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum LinkedAgentOutcome {
    /// Successful message or task.
    Completed {
        /// Response of the remote member.
        text: String,
    },
    /// Unsuccessful task or failed delivery.
    Failed {
        /// Remote state or error.
        message: String,
        /// Optional response from the remote member.
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
}

/// Snapshot of a remote member. The last outcome stays available until unlink.
#[derive(Clone, Debug)]
pub struct LinkedAgentMember {
    /// Address within the team.
    pub name: String,
    /// Stable transport identity.
    pub agent_id: String,
    /// Protocol of the remote transport.
    pub protocol: String,
    /// Description supplied at link, absent by default.
    pub description: Option<String>,
    /// Availability, independent of whether a remote task succeeded.
    pub status: &'static str,
    /// Last settlement, absent before the first one.
    pub outcome: Option<LinkedAgentOutcome>,
    /// Diagnostic of the last transport failure, cleared on successful delivery.
    pub error: Option<String>,
}

impl super::Channel<'_> {
    pub(in crate::run_engine::session::team_sessions) fn settle_send(
        self,
        ticket: LinkedSendId,
        reply: (bool, Result<LinkedAgentResult, Error>),
        stamp: Stamp,
    ) -> Result<Option<LinkedSettlement>, ManagedFault> {
        let LinkedSendId(LinkId(peer), id) = ticket;
        let Some(member) = self.peers.hosted.get(peer) else {
            return Ok(None);
        };
        let name = member.metadata.name.clone();
        let (started, result) = reply;
        let kind = match &result {
            Ok(_) => ResultKind::Returned,
            Err(Error::Cancelled { .. }) => ResultKind::Cancelled,
            Err(_) if !started => ResultKind::Cancelled,
            Err(_) => ResultKind::Threw,
        };
        let (result, error) = match result {
            Ok(value) => (Some(value), None),
            Err(error) => (None, Some(error)),
        };
        let receipt = Completion {
            peer,
            id,
            kind,
            started,
            result,
            stamp: Some(stamp),
            error: error.as_ref().map(|e| match e {
                Error::Tool { message, .. } | Error::Model { message, .. } | Error::Limit { message, .. } => {
                    message.clone()
                }
                other => other.to_string(),
            }),
        };
        Ok(self.complete_linked(receipt)?.map(|row| row.project(name, error)))
    }
}

impl super::Channel<'_> {
    pub(in crate::run_engine::session::team_sessions) fn confirm_send(
        self,
        ticket: LinkedSendId,
    ) -> Result<Option<AgentMessageRecord>, ManagedFault> {
        let LinkedSendId(LinkId(peer), id) = ticket;
        Ok(self
            .confirm_linked(peer, id)?
            .and_then(|row| row.accepted.map(Into::into)))
    }
}

impl Finished<'_> {
    fn project(self, name: String, cause: Option<Error>) -> LinkedSettlement {
        let result = self.accepted.map(|record| record.linked_receipt()).ok_or_else(|| {
            cause.unwrap_or_else(|| Error::Tool {
                code: "TEAM_LINKED_RESULT_LIMIT".into(),
                message: self.error.clone().unwrap_or_default(),
            })
        });
        let event = self.event.map(|_| match &result {
            Ok(_) => AgentTeamEvent::MemberRunEnd(name.clone(), None),
            Err(error) => AgentTeamEvent::MemberRunError(name.clone(), self.error.unwrap_or_else(|| error.to_string())),
        });
        LinkedSettlement {
            result,
            event,
            acknowledge: self.completion == super::Settlement::Acknowledge,
            ready: self.ready.and_then(|send| send.work(&name)),
        }
    }
}
