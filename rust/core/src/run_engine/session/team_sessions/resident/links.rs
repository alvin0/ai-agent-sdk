//! Peer capabilities live in the host. The coordinator owns their queue and outcomes.
pub use super::super::coordinator::linked_transport::typed::{
    LinkId, LinkedAgentMember, LinkedAgentOutcome, LinkedReservation, LinkedSendId, LinkedSettlement, LinkedWork,
};
use super::{AgentMessage, Batch, Delivery, Error, Moment, SendAgentMessageResult, Team};
mod result;

/// Deadline reason for a linked transport. The interval includes time spent queued.
pub const LINKED_TIMEOUT: &str = "The operation was aborted due to timeout";
pub use result::{LinkedAgentResult, LinkedAgentResultKind};

/// Link a remote address. The metadata is fixed for the lifetime of the link.
pub struct PeerDescription {
    /// Local address of the remote agent.
    pub name: String,
    /// Identity assigned by the transport.
    pub agent_id: String,
    /// Protocol used for delivery.
    pub protocol: String,
    /// User-facing description, absent by default.
    pub description: Option<String>,
}

/// Send one accepted message or wait for the linked transport's reply.
pub enum MessagePlan {
    /// Accepted locally. Release any ready work before returning the receipt.
    Local(SendAgentMessageResult, Batch),
    /// The host retains the pending caller until completion.
    Linked(LinkedReservation),
}

impl Team {
    /// Register a transport by identity and reserve its address.
    pub fn link_agent(&mut self, peer: PeerDescription, now: Moment) -> Result<(LinkId, LinkedAgentMember), Error> {
        Ok(self.state.0.coordinator()?.link(peer, now.into())?)
    }

    /// Read the last outcome and availability of the current link.
    pub fn peer(&self, id: LinkId) -> Result<LinkedAgentMember, Error> {
        let owner = self
            .state
            .0
            .managed
            .as_ref()
            .ok_or_else(|| Error::host("team unavailable"))?;
        Ok(owner.peer_view(id)?)
    }

    /// Detach only an idle agent. A stale id cannot detach a replacement.
    pub fn unlink(&mut self, id: LinkId) -> Result<(), Error> {
        Ok(self.state.unlink(id)?)
    }

    /// Reserve the mailbox before dispatch. Local delivery remains synchronous.
    pub fn prepare_message(
        &mut self,
        addresses: (&str, &str),
        message: AgentMessage,
        options: (Delivery, Moment),
    ) -> Result<MessagePlan, Error> {
        if self
            .state
            .0
            .managed
            .as_ref()
            .is_some_and(|owner| owner.external_member(addresses.1))
        {
            let (delivery, now) = options;
            return Ok(MessagePlan::Linked(self.state.reserve_remote(
                addresses,
                message,
                (delivery, now.into()),
            )?));
        }
        let (receipt, batch) = self.send_message(addresses, message, options)?;
        Ok(MessagePlan::Local(receipt, batch))
    }

    /// Publish the delivery to readers. A second acknowledgement is ignored.
    pub fn confirm_message(&mut self, id: LinkedSendId) -> Result<Option<super::AgentMessageRecord>, Error> {
        let owner = self
            .state
            .0
            .managed
            .as_mut()
            .ok_or_else(|| Error::host("team unavailable"))?;
        Ok(owner.channel().confirm_send(id)?)
    }

    /// Settle one delivery. The next send is released by the same receipt.
    pub fn settle_message(
        &mut self,
        id: LinkedSendId,
        reply: (bool, Result<LinkedAgentResult, Error>),
        now: Moment,
    ) -> Result<Option<LinkedSettlement>, Error> {
        let owner = self
            .state
            .0
            .managed
            .as_mut()
            .ok_or_else(|| Error::host("team unavailable"))?;
        Ok(owner.channel().settle_send(id, reply, now.into())?)
    }
}
