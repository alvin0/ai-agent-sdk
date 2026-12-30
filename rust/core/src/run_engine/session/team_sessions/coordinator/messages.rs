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
        self.worker_address(name).map(|(_, member)| member)
    }

    /// A worker that waits for its slot or its setup has a reserved name, but it is not in the team yet.
    pub(in crate::run_engine::session::team_sessions) fn worker_address(
        &self,
        name: &str,
    ) -> Option<(super::WorkerId, MemberId)> {
        let worker = self.members.lookup(name)?;
        let member = member_id(worker).ok()?;
        (!self.timeline.awaits_admission(member)).then_some((worker, member))
    }

    pub(super) fn reserved(&self, name: &str) -> bool {
        self.members
            .lookup(name)
            .and_then(|id| member_id(id).ok())
            .is_some_and(|member| self.timeline.awaits_admission(member))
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
            (input, delivery, self.limits.message_bytes),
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
                    agent: peer.metadata.agent_id.as_deref().unwrap_or_default(),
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
        Ok(result)
    }

    pub(super) fn frame_for_lead(
        &mut self,
        (name, agent): (&str, &str),
        text: String,
        at: &str,
    ) -> Result<Prepared, ManagedFault> {
        let [id, local] = [self.identity.allocate()?, self.identity.allocate()?];
        Ok(Record::frame(
            (&self.identity.team_id, id, local, at),
            (Address { name, agent }, self.sender_address(MemberId::LEAD.into())?),
            (Input::Text(text), Delivery::Quiet, self.limits.message_bytes),
        )?)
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
            (Input::Text(task.to_owned()), Delivery::Quiet, self.limits.message_bytes),
        )?)
    }

    pub(super) fn publish_task(&mut self, worker: MemberId, task: Staged) -> Result<(), ManagedFault> {
        let Some(task) = self.hold_for_host(worker, task) else {
            return Ok(());
        };
        let record = self.mailbox.publish(task)?;
        if self.timeline.observing() {
            self.timeline.task_accepted(worker, record.clone());
        }
        Ok(())
    }

    pub(in crate::run_engine::session::team_sessions) fn messages(
        &self,
    ) -> Vec<super::super::resident::AgentMessageRecord> {
        self.mailbox.records()
    }

    pub(in crate::run_engine::session::team_sessions) fn mailbox_view(&self) -> Result<String, WireFault> {
        self.mailbox.project()
    }
}

impl From<Fault> for ManagedFault {
    fn from(error: Fault) -> Self {
        let (code, message) = match error {
            Fault::Wire(error) => return error.into(),
            Fault::Empty => ("TEAM_INVALID_MESSAGE", "message must be a non-empty string".into()),
            Fault::MessageLimit(limit) => (
                "TEAM_MESSAGE_LIMIT",
                format!("A2A message exceeds the {limit}-byte limit"),
            ),
            Fault::LinkedResultLimit(limit) => (
                "TEAM_LINKED_RESULT_LIMIT",
                format!("linked A2A result exceeds the {limit}-byte limit"),
            ),
            Fault::MailboxLimit(error, limit) => {
                let unit = match error {
                    crate::interop::MailboxLimit::Messages => "message",
                    crate::interop::MailboxLimit::Bytes => "byte",
                };
                return Self::Roster {
                    code: "TEAM_MAILBOX_LIMIT",
                    message: format!("A2A team reached its {limit}-{unit} mailbox limit"),
                };
            }
        };
        Self::Argument { code, message }
    }
}
