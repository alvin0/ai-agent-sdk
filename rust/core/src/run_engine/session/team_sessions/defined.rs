//! Connected sessions. The team owns addresses, delivery order and results.
//! Hosts hold one live session and at most one runner per address.
mod controls;
mod outcome;
use super::{
    super::{host_member_outcome::HostOutcome, managed_queue::Status},
    wake::WakeQueue,
};
use std::sync::{Arc, Mutex};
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
    team::{self, DefinedMember, JoinedMember, Roster, defaults, managed_catalog, member_support},
};
use std::collections::{BTreeMap, VecDeque};

pub use controls::{Control, ControlResult};
pub use wait::Join;

/// Named sessions connected without an implicit lead. A team admits eight members by default.
pub struct Connected {
    id: String,
    roster: Roster,
    members: BTreeMap<u32, Local>,
    timeline: Timeline,
    mailbox: Mailbox,
    closed: bool,
    graph: Arc<Mutex<crate::interop::WaitGraph>>,
    last_message: u64,
}

struct Local {
    name: String,
    agent: String,
    role: TeamRole,
    description: Option<String>,
    conversation: String,
    input: VecDeque<crate::model::Message>,
    running: bool,
    wake: bool,
    wakes: WakeQueue<u64>,
    outcome: Option<HostOutcome>,
}

impl Local {
    fn request(&mut self, delivery: Delivery, id: u64) -> bool {
        delivery == Delivery::Wakeup && self.wakes.request(id).is_some() && !self.running
    }

    fn requested(&self) -> bool {
        !self.running && self.wakes.active().is_some()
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
    /// Team controls are enabled by default.
    pub tools: Option<bool>,
    /// Reporting access permits quiet delivery only. Full access is the default.
    pub reporting: bool,
}

impl Connected {
    /// Create an empty local team with a fresh history.
    pub fn new(id: String, now: Moment) -> Result<Self, Error> {
        team::validate_team_id(&id).map_err(|e| Error::config(e.message))?;
        Ok(Self {
            roster: Roster::new(id.clone(), f64::from(defaults::MEMBERS)),
            id,
            graph: Arc::default(),
            last_message: 0,
            closed: false,
            members: BTreeMap::new(),
            mailbox: Mailbox::default(),
            timeline: Timeline::new(now.elapsed_ms),
        })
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
            let key = (entry.slot, entry.name.clone(), entry.role);
            reserved.push(key);
            if failure.is_some() {
                continue;
            }
            match open(entry) {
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
                    description: profile.description,
                    running: false,
                    wakes: WakeQueue::new(),
                    wake: false,
                    outcome: None,
                    input: VecDeque::new(),
                };
                self.members.insert(slot, member);
                (slot, port)
            })
            .collect())
    }

    /// Captured members in registration order.
    pub fn snapshot(&self, now: Moment) -> TeamSnapshot {
        self.timeline.owned(&self.id, &Stamp::from(now))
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
        super::resident::CleanupDeadline::team(&self.id, crate::team::teardown::DEFAULT_MS)
    }

    /// Start a direct turn or the next scheduled wake. Ignore a wake covered by an earlier turn.
    pub fn start(&mut self, slot: u32, wake: bool) -> Result<bool, Error> {
        self.active()?;
        let member = self.member(slot)?;
        if wake && !member.requested() {
            return Ok(false);
        }
        member.running = true;
        member.wake = wake;
        Ok(true)
    }

    /// Inject accepted messages into the addressed session before the next effect.
    pub fn deliver(&mut self, slot: u32, session: &mut Session) -> Result<(), Error> {
        let member = self.member(slot)?;
        while let Some(message) = member.input.pop_front() {
            session.inject_team_message(message)?;
        }
        Ok(())
    }

    /// Settle a wake and release a follow-up if new input is waiting.
    pub fn settle(
        &mut self,
        slot: u32,
        answer: &Result<Response, Error>,
        session: Option<&Session>,
    ) -> Result<bool, Error> {
        let member = self.member(slot)?;
        member.running = false;
        let unanswered = !member.input.is_empty() || session.is_none_or(|s| s.state.has_unanswered_input());
        let (record, again) = member.wakes.after_turn(member.wake, unanswered);
        if record {
            let outcome = HostOutcome::from_response(answer);
            let status = if outcome.error().is_some() {
                Status::Failed
            } else {
                Status::Completed
            };
            member.outcome = Some(outcome);
            self.timeline.worker_settled(MemberId(slot), (status, false));
        }
        Ok(again && !self.closed)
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
