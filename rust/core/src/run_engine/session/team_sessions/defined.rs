//! Connected sessions. The team owns addresses, delivery order and results.
//! Hosts hold one live session and at most one runner per address.
mod admission;
pub use admission::{Admission, StartHold};
mod controls;
mod delivery;
pub use delivery::Injection;
mod links;
mod operations;
use super::resident::{AgentTeamEvent, TeamObserver};
use crate::run_engine::agent::Cancel;
pub use operations::{Activity, AgentTeamAddress, MessageDispatch};
mod options;
pub use options::AgentTeamOptions;
mod outcome;
use super::super::{host_member_outcome::HostOutcome, managed_queue::Status};
mod wake;
use crate::interop::TeamWakeState;
use std::sync::{Arc, Mutex};
pub use wake::WakeTask;
mod wait;
use super::{
    MemberId,
    mailbox::{self, Address, Delivery, Mailbox, Record},
    resident::{AgentMessageRecord, TeamRole, TeamSnapshot},
    timeline::{MemberIdentity, Timeline},
};
use crate::{
    run_engine::{
        agent::{Error, Moment, Response, Session},
        session::Stamp,
    },
    team::{self, DefinedMember, JoinedMember, Roster, defaults, managed_catalog},
};
use std::collections::{BTreeMap, VecDeque};

pub use controls::{Control, ControlResult};
pub use wait::Join;

/// Named sessions connected without an implicit lead. A team admits eight members by default.
pub struct Connected {
    limits: super::coordinator::delivery::DeliveryLimits,
    max_message_bytes: u32,
    dispose_ms: u64,
    observer_timeout: std::time::Duration,
    id: String,
    peers: super::coordinator::linked_transport::Peers,
    roster: Roster,
    members: BTreeMap<u32, Local>,
    timeline: Timeline,
    mailbox: Mailbox,
    closed: bool,
    disposal: std::collections::VecDeque<team::membership::Clear>,
    graph: Arc<Mutex<crate::interop::WaitGraph>>,
    last_message: u64,
    listening: bool,
    events: Vec<AgentTeamEvent>,
}

struct Local {
    name: String,
    agent: String,
    role: TeamRole,
    description: Option<String>,
    conversation: String,
    options: controls::Guidance,
    last: Option<HostOutcome>,
    input: VecDeque<crate::model::Message>,
    running: bool,
    signals: admission::Signals,
    wake: Option<wake::Lease>,
    through: Option<f64>,
    error: Option<String>,
    wakes: TeamWakeState,
    outcome: Option<HostOutcome>,
}

impl Profile {
    fn validate_description(&self, limit: u32) -> Result<(), Error> {
        if let Some(description) = &self.description {
            team::validation::description(description, limit).map_err(|err| Error::config(err.message))?;
        }
        Ok(())
    }
}

impl Local {
    fn requested(&self) -> bool {
        self.wakes.pending()
    }

    fn address(&self) -> Address<'_> {
        Address {
            name: &self.name,
            agent: &self.agent,
        }
    }
}

/// Options attached to a single local session.
#[derive(Default)]
pub struct Profile {
    /// Optional session conversation id. Takes precedence over the team's default.
    pub conversation_id: Option<String>,
    /// Description for other members, hidden by default.
    pub description: Option<String>,
    /// Additional instructions for this member, absent by default.
    pub collaboration: Option<String>,
    /// Instructions included in the team prompt, absent by default.
    pub instructions: Option<String>,
    /// Peer type used for lifecycle matching. Defaults to worker.
    pub agent_type: Option<String>,
    /// Optional first assignment sent to the peer's start hook.
    pub lifecycle_task: Option<String>,
    external: bool,
    /// Team controls are enabled by default.
    pub tools: Option<bool>,
    /// Reporting access permits quiet delivery only. Full access is the default.
    pub reporting: bool,
}

impl Connected {
    /// Activity of an attached session. A scheduled wake is not yet a run.
    pub fn is_running(&self, slot: u32) -> Result<bool, Error> {
        Ok(self.local(slot)?.running)
    }
    /// Retained answer of a custom session. No result is claimed.
    pub fn last_answer(&self, slot: u32) -> Result<Option<HostOutcome>, Error> {
        let local = self.local(slot)?;
        Ok(local.last.as_ref().or(local.outcome.as_ref()).cloned())
    }

    /// Create an empty local team with a fresh history.
    pub fn new(id: String, now: Moment) -> Result<Self, Error> {
        Self::configured(id, now, AgentTeamOptions::default())
    }

    /// Resolve an address in the definition. No implicit alias is created when a member was renamed.
    pub fn session(members: &[(String, u32)], name: &str) -> Result<u32, Error> {
        members
            .iter()
            .find_map(|(key, slot)| (key == name).then_some(*slot))
            .ok_or_else(|| Error::config(team::Composition::missing(name)))
    }

    fn active(&self) -> Result<(), Error> {
        if self.closed {
            return Err(Error::Team(crate::run_engine::agent::TeamError::Closed));
        }
        Ok(())
    }

    /// Validate all addresses and reserve the entire definition. Roll back on the first failed session.
    pub fn connect<T, U>(
        &mut self,
        entries: Vec<DefinedMember<T>>,
        now: Moment,
        mut open: impl FnMut(JoinedMember<T>) -> Result<(U, Profile, String, String), Error>,
    ) -> Result<Vec<(u32, U)>, Error> {
        self.active()?;
        let entries = self.roster.define(entries).map_err(Error::config)?;
        let mut reserved = Vec::new();
        let mut opened = Vec::new();
        let mut failure = None;
        for entry in entries {
            reserved.push((entry.slot, entry.name.clone(), entry.role));
            if failure.is_some() {
                continue;
            }
            match open(entry).and_then(|opened| {
                opened.1.validate_description(self.limits.max_metadata_bytes)?;
                Ok(opened)
            }) {
                Ok(result) => opened.push(result),
                Err(error) => failure = Some(error),
            }
        }
        if let Some(error) = failure {
            for (slot, name, _) in reserved.into_iter().rev() {
                self.roster.remove(&name, true, Some(slot));
            }
            return Err(error);
        }
        Ok(reserved
            .into_iter()
            .zip(opened)
            .map(|((slot, name, role), (port, profile, agent, conversation))| {
                let identity = MemberIdentity {
                    name: &name,
                    agent_id: &agent,
                    conversation_id: Some(&conversation),
                };
                self.timeline.attach_ready(MemberId(slot), identity, (role, &now.at));
                let member = Local {
                    name,
                    role,
                    agent,
                    conversation,
                    options: profile.guidance(),
                    last: None,
                    description: profile.description,
                    running: false,
                    signals: Default::default(),
                    wakes: TeamWakeState::default(),
                    wake: None,
                    through: None,
                    error: None,
                    outcome: None,
                    input: VecDeque::new(),
                };
                if self.listening {
                    self.timeline.member_attached(member.metadata().attachment());
                }
                self.members.insert(slot, member);
                (slot, port)
            })
            .collect())
    }

    /// Captured members in registration order.
    pub fn snapshot(&self, now: Moment) -> Result<TeamSnapshot, Error> {
        let stamp = Stamp::from(now);
        let mut snapshot = self.timeline.owned(&self.id, &stamp);
        self.peers.extend_snapshot(&mut snapshot, &stamp)?;
        Ok(snapshot)
    }

    /// The accepted message log in delivery order.
    pub fn messages(&self) -> Vec<AgentMessageRecord> {
        self.mailbox.records()
    }

    fn lookup(&self, name: &str) -> Result<u32, Error> {
        self.roster
            .require(name, false)
            .map_err(|prefix| Error::tool(format!("{prefix}{name}'")))
    }

    fn local(&self, slot: u32) -> Result<&Local, Error> {
        self.members
            .get(&slot)
            .ok_or_else(|| Error::host("detached team session"))
    }

    fn member(&mut self, slot: u32) -> Result<&mut Local, Error> {
        self.members
            .get_mut(&slot)
            .ok_or_else(|| Error::host("detached team session"))
    }

    /// A wake waits for an active session. A concurrent application run fails immediately.
    pub fn busy(&self, slot: u32, wake: bool) -> Result<(), Error> {
        self.active()?;
        if wake {
            return Ok(());
        }
        Err(Error::host(crate::agent_definition::busy_message(
            &self.local(slot)?.agent,
            "run",
        )))
    }

    /// A single deadline for all the sessions, 30 seconds by default.
    pub fn disposal_deadline(&self) -> super::resident::CleanupDeadline {
        super::resident::CleanupDeadline::team(&self.id, self.dispose_ms)
    }

    /// Inject accepted messages into the addressed session before the next effect.
    pub fn deliver(&mut self, slot: u32, session: &mut Session) -> Result<(), Error> {
        let member = self.member(slot)?;
        while let Some(message) = member.input.pop_front() {
            session.inject_team_message(message)?;
        }
        Ok(())
    }

    /// Stop admission and release the member graph. Returns false after the first call.
    pub fn close(&mut self) -> bool {
        if self.closed {
            return false;
        }
        self.closed = true;
        drop(self.timeline.forget_members());
        self.roster.clear();
        self.members.clear();
        true
    }
}
