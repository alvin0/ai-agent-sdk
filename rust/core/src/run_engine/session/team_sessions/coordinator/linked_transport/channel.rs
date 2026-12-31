//! The same per-peer queue serves resident teams, defined sessions and the wire driver.
use super::super::super::{
    mailbox::{Address, Confirmed, Delivery, Input, Mailbox},
    resident::PeerDescription,
    timeline::Timeline,
};
use super::{
    super::{delivery::DeliveryLimits, hosted_peers::HostedPeers, linked_delivery::Sends},
    Coordinator, ManagedFault, PeerId, Record, Reservation, SendId, Stamp, rejection,
    typed::{LinkId, LinkedReservation},
    unknown,
};
use crate::run_engine::agent::Error;
use std::collections::BTreeMap;

#[derive(Default)]
pub(in crate::run_engine::session::team_sessions) struct Peers {
    pub(in crate::run_engine::session::team_sessions::coordinator) hosted: HostedPeers,
    pub(in crate::run_engine::session::team_sessions::coordinator) linked_sends: Sends<Reservation>,
    pub(super) confirmations: BTreeMap<(PeerId, SendId), Confirmed>,
}

pub(in crate::run_engine::session::team_sessions) struct Channel<'a> {
    pub(super) peers: &'a mut Peers,
    pub(super) delivery: &'a DeliveryLimits,
    pub(super) mailbox: &'a mut Mailbox,
    pub(super) timeline: &'a mut Timeline,
    pub(super) closing: bool,
}

impl Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn channel(&mut self) -> Channel<'_> {
        self.peers
            .channel(&self.delivery, &mut self.mailbox, (&mut self.timeline, self.closing))
    }
}

impl Peers {
    pub(in crate::run_engine::session::team_sessions) fn channel<'a>(
        &'a mut self,
        delivery: &'a DeliveryLimits,
        mailbox: &'a mut Mailbox,
        (timeline, closing): (&'a mut Timeline, bool),
    ) -> Channel<'a> {
        Channel {
            peers: self,
            delivery,
            mailbox,
            timeline,
            closing,
        }
    }

    pub(in crate::run_engine::session::team_sessions::coordinator) fn peer_busy(&self, id: PeerId) -> bool {
        self.linked_sends.active(id).is_some() || self.hosted.get(id).is_some_and(|p| p.wake_active())
    }

    pub(in crate::run_engine::session::team_sessions) fn busy(&self, id: LinkId) -> bool {
        self.peer_busy(id.0)
    }

    pub(in crate::run_engine::session::team_sessions) fn attach(
        &mut self,
        description: PeerDescription,
        limit: u32,
        stamp: Stamp,
    ) -> Result<LinkId, ManagedFault> {
        let name = description.name.clone();
        // Connected already reserved capacity and checked name conflicts in its roster.
        self.hosted
            .admit(
                description.parts(stamp),
                (false, 0, usize::MAX, usize::try_from(limit).unwrap_or(usize::MAX)),
            )
            .map(LinkId)
            .map_err(|failure| rejection(name, failure))
    }

    pub(in crate::run_engine::session::team_sessions) fn all(&self) -> impl Iterator<Item = LinkId> + '_ {
        self.hosted.members().map(|(id, _)| LinkId(id))
    }

    pub(in crate::run_engine::session::team_sessions) fn views(
        &self,
    ) -> impl Iterator<Item = impl serde::Serialize + '_> + '_ {
        self.hosted
            .members()
            .map(|(id, member)| member.view(Some(self.peer_busy(id))))
    }

    pub(in crate::run_engine::session::team_sessions) fn frame(
        &self,
        id: LinkId,
        (team, number, at): (&str, u64, &str),
        (sender, body, limit): (Address<'_>, Input, u32),
    ) -> Result<super::Prepared, ManagedFault> {
        let peer = self.hosted.get(id.0).ok_or_else(|| unknown("detached"))?;
        let recipient = Address {
            name: &peer.metadata.name,
            agent: peer.metadata.agent_id.as_deref().unwrap_or_default(),
        };
        Record::frame(
            (team, format!("message-{number}"), format!("input-{number}"), at),
            (sender, recipient),
            (body, Delivery::Wakeup, limit),
        )
        .map_err(Into::into)
    }

    fn check_unlink(&self, id: LinkId) -> Result<Option<String>, ManagedFault> {
        let Some(peer) = self.hosted.get(id.0) else {
            return Ok(None);
        };
        let name = &peer.metadata.name;
        if let Some(message) = crate::team::linked::unlink_refusal(name, self.busy(id)) {
            return Err(super::argument("TEAM_MEMBER_RUNNING", message));
        }
        Ok(Some(name.clone()))
    }
}

impl Channel<'_> {
    pub(in crate::run_engine::session::team_sessions) fn send(
        self,
        (id, name): (LinkId, &str),
        frame: super::Prepared,
    ) -> Result<LinkedReservation, Error> {
        Ok(self.submit(id.0, frame, true)?.reservation(name))
    }

    pub(super) fn drop_peer(&mut self, id: PeerId, running: bool) -> Result<Vec<SendId>, ManagedFault> {
        let Some(peer) = self.peers.hosted.get(id) else {
            return Ok(Vec::new());
        };
        let name = peer.metadata.name.clone();
        self.peers
            .hosted
            .detach(id, running)
            .map_err(|error| rejection(name, error))?;
        let mut retired = Vec::new();
        for (id, send) in self.peers.linked_sends.detach(id) {
            self.mailbox.cancel_linked(send);
            retired.push(id);
        }
        Ok(retired)
    }

    pub(in crate::run_engine::session::team_sessions) fn unlink(
        mut self,
        id: LinkId,
    ) -> Result<Option<String>, ManagedFault> {
        let name = self.peers.check_unlink(id)?;
        if name.is_some() {
            self.drop_peer(id.0, false)?;
        }
        Ok(name)
    }
}
