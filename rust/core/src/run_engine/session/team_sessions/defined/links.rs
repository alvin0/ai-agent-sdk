//! Connected names reserve the same mailbox and transport slots as a managed lead.
use super::super::{
    coordinator::{host_send::quiet_to_remote, linked_transport::Channel},
    resident::{
        CleanupDeadline, LinkId, LinkedAgentMember, LinkedAgentResult, LinkedReservation, LinkedSendId,
        LinkedSettlement, PeerDescription,
    },
};
use super::{AgentTeamEvent, Connected, Delivery, Error, Moment, mailbox};

impl Connected {
    fn channel(&mut self) -> Channel<'_> {
        self.peers
            .channel(&self.limits, &mut self.mailbox, (&mut self.timeline, self.closed))
    }

    /// Attach a remote address. Shares the admission and storage limits of local sessions.
    pub fn link_agent(&mut self, peer: PeerDescription, now: Moment) -> Result<LinkId, Error> {
        self.active()?;
        self.roster.admit(&peer.name).map_err(Error::config)?;
        let name = peer.name.clone();
        let id = self.peers.attach(peer, self.limits.max_metadata_bytes, now.into())?;
        self.roster.insert(name, (false, false), id.number());
        if self.listening {
            self.publish(Some(AgentTeamEvent::MemberLinked(self.peer(id)?)));
        }
        Ok(id)
    }

    /// Current link state. A previous registration does not resolve to its replacement.
    pub fn peer(&self, id: LinkId) -> Result<LinkedAgentMember, Error> {
        Ok(self.peers.peer_view(id)?)
    }

    /// Drop an idle link. A second unlink is harmless.
    pub fn unlink(&mut self, id: LinkId) -> Result<(), Error> {
        self.active()?;
        if let Some(name) = self.channel().unlink(id)? {
            self.roster.remove(&name, false, Some(id.number()));
        }
        Ok(())
    }

    /// Return a transport cancellation target and its single shared deadline, if linked.
    pub fn link_cancellation(&self, name: &str) -> Option<(LinkId, CleanupDeadline)> {
        Some((
            self.peers.link_named(name)?,
            CleanupDeadline::member(name, self.dispose_ms),
        ))
    }

    pub(super) fn remote(
        &mut self,
        sender: u32,
        (id, name): (LinkId, &str),
        (input, delivery, now): (mailbox::Input, Delivery, Moment),
    ) -> Result<LinkedReservation, Error> {
        if delivery == Delivery::Quiet {
            return Err(quiet_to_remote(name).into());
        }
        let number = self
            .last_message
            .checked_add(1)
            .ok_or_else(|| Error::host("message id exhausted"))?;
        let frame = self.peers.frame(
            id,
            (&self.id, number, &now.at),
            (self.local(sender)?.address(), input, self.max_message_bytes),
        )?;
        let reservation = self.channel().send((id, name), frame)?;
        self.last_message = number;
        Ok(reservation)
    }

    /// Publish a transport start just before polling it for the first time.
    pub fn transport_start(&mut self, name: &str) -> Result<(), Error> {
        self.active()?;
        self.publish(Some(AgentTeamEvent::MemberRunStart(name.to_owned())));
        Ok(())
    }

    /// Resolve a transport operation and take any work it released.
    pub fn settle_message(
        &mut self,
        id: LinkedSendId,
        reply: (bool, Result<LinkedAgentResult, Error>),
        now: Moment,
    ) -> Result<Option<LinkedSettlement>, Error> {
        let mut effect = self.channel().settle_send(id, reply, now.into())?;
        if let Some(effect) = &mut effect {
            self.publish(effect.event.take());
        }
        Ok(effect)
    }

    /// Commit one successful delivery after successor activation. Duplicate acknowledgements are ignored.
    pub fn confirm_message(&mut self, id: LinkedSendId) -> Result<(), Error> {
        if let Some(message) = self.channel().confirm_send(id)? {
            self.publish(Some(AgentTeamEvent::MessageAccepted(message)));
        }
        Ok(())
    }
}
