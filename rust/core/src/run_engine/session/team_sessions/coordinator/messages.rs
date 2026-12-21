//! Route quiet reporting messages between owned member sessions.
use super::super::mailbox::{Address, Delivery, Fault, Input, Prepared, Record, Staged};
use super::{Coordinator, ManagedFault, MemberId, hosted_peers::PeerId, member_id, worker_id};
use crate::{model::Message, run_engine::wire::WireFault};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Sender {
    Managed(MemberId),
    Attached(PeerId),
}

impl From<MemberId> for Sender {
    fn from(member: MemberId) -> Self {
        Self::Managed(member)
    }
}

impl Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn address(&self, name: &str) -> Option<MemberId> {
        if self.lead_name == name {
            return Some(MemberId::LEAD);
        }
        self.members.lookup(name).and_then(|id| member_id(id).ok())
    }

    pub(in crate::run_engine::session::team_sessions) fn member_name(
        &self,
        member: MemberId,
    ) -> Result<&str, ManagedFault> {
        if member == MemberId::LEAD {
            return Ok(&self.lead_name);
        }
        self.members
            .worker_identity(worker_id(member)?)
            .map(|(name, _, _)| name)
            .ok_or_else(|| super::RosterFault::UnknownWorker.into())
    }

    pub(super) fn frame_message(
        &mut self,
        (sender, target): (impl Into<Sender>, MemberId),
        (input, delivery): (Input, Delivery),
        at: &str,
    ) -> Result<Prepared, ManagedFault> {
        let envelope = self.identity.allocate()?;
        let local = self.identity.allocate()?;

        Ok(Record::frame(
            (&self.identity.team_id, envelope, local, at),
            (self.sender_address(sender.into())?, self.sender_address(target.into())?),
            (input, delivery, self.message_byte_limit),
        )?)
    }

    pub(super) fn sender_address(&self, sender: Sender) -> Result<Address<'_>, ManagedFault> {
        match sender {
            Sender::Managed(member) if member == MemberId::LEAD => Ok(Address {
                name: &self.lead_name,
                agent: &self.lead_agent_id,
            }),
            Sender::Managed(member) => self
                .members
                .worker_identity(worker_id(member)?)
                .map(|(name, agent, _)| Address { name, agent })
                .ok_or_else(|| super::RosterFault::UnknownWorker.into()),
            Sender::Attached(id) => self
                .hosted
                .get(id)
                .filter(|peer| !peer.remote())
                .map(|peer| Address {
                    name: &peer.metadata.name,
                    agent: &peer.metadata.agent_id,
                })
                .ok_or_else(|| super::RosterFault::UnknownWorker.into()),
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn deliver_message(
        &mut self,
        prepared: Prepared,
        inject: impl FnOnce(Message) -> Result<u32, WireFault>,
    ) -> Result<&Record, ManagedFault> {
        let result = self.mailbox.deliver(prepared, |message| {
            inject(message).map(|_| ()).map_err(ManagedFault::from)
        })?;
        self.timeline.record();
        Ok(result)
    }

    pub(super) fn frame_task(
        &mut self,
        (name, agent): (&str, &str),
        task: &str,
        at: &str,
    ) -> Result<Prepared, ManagedFault> {
        let id = self.identity.allocate()?;
        let local = self.identity.allocate()?;
        Ok(Record::frame(
            (&self.identity.team_id, id, local, at),
            (
                Address {
                    name: &self.lead_name,
                    agent: &self.lead_agent_id,
                },
                Address { name, agent },
            ),
            (Input::Text(task.to_owned()), Delivery::Quiet, self.message_byte_limit),
        )?)
    }

    pub(super) fn publish_task(&mut self, task: Staged) -> Result<(), ManagedFault> {
        let record = self.mailbox.publish(task)?;
        if self.timeline.observing() {
            self.timeline.message_accepted(record.clone());
        }
        Ok(())
    }

    pub(in crate::run_engine::session::team_sessions) fn mailbox_view(&self) -> Result<String, WireFault> {
        self.mailbox.project()
    }
}

impl From<Fault> for ManagedFault {
    fn from(error: Fault) -> Self {
        let (code, message) = match error {
            Fault::Wire(error) => return error.into(),
            Fault::Empty => ("TEAM_INVALID_MESSAGE", "message must have non-empty content".into()),
            Fault::MessageLimit(limit) => (
                "TEAM_MESSAGE_LIMIT",
                format!("A2A message must not exceed {limit} bytes"),
            ),
            Fault::LinkedResultLimit(limit) => (
                "TEAM_LINKED_RESULT_LIMIT",
                format!("linked A2A result exceeds the {limit}-byte limit"),
            ),
            Fault::MailboxLimit(error) => ("TEAM_MAILBOX_LIMIT", format!("team mailbox limit reached: {error:?}")),
        };
        Self::Argument { code, message }
    }
}
