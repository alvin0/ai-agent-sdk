//! A resident coordinator. Member effects, generations and wakes follow the
//! same batch protocol as the wire adapter. The host owns every pending future.
mod factory;
pub use factory::*;
mod batch;
mod presets;
pub use presets::*;
mod cleanup;
pub use crate::team::teardown::{TeamClose, TeamStep, WorkerClose, WorkerStep};
pub use cleanup::{CleanupDeadline, MemberCancellation};
mod board;
pub use board::*;
mod join;
mod links;
mod observation;
pub use links::*;
mod options;
pub use observation::*;
mod store;
mod transition;
pub use super::timeline::WakeReason as TeamWakeReason;
pub use options::*;
pub use store::*;
/// Lower bound for a requested worker wait when the application supplies no override.
pub const DEFAULT_MIN_WAIT_TIMEOUT_MS: u32 = 10_000;
use super::{Generation, JsonTeamSessions, ManagedFault, MemberId, coordinator};
use crate::run_engine::{
    Fault, WireFault,
    session::{
        agent::{Definition, Error, Moment, RequestSettings},
        managed_request::SpawnRequest,
    },
};
pub use batch::{Batch, Cancellation, Dispatch, Pause};
use std::collections::BTreeMap;

/// Admission limits. Omitted fields use the managed team's defaults.
#[derive(Clone, Copy, Debug, Default)]
pub struct Limits {
    /// Maximum number of simultaneous workers.
    pub workers: Option<u32>,
    /// Maximum number of workers queued behind them.
    pub queued: Option<u32>,
    /// Cap on retained worker results.
    pub retained: Option<u32>,
    /// Time allowed per worker run, in milliseconds.
    pub worker_timeout_ms: Option<u32>,
    /// Maximum nesting of managed workers.
    pub max_depth: Option<u32>,
}

/// Identities assigned by the host before admission.
pub struct Settings {
    /// Public identifier of this team.
    pub id: String,
    /// Seed for deterministic local identities, 16 bytes encoded as hex.
    pub seed: String,
    /// Address for the lead.
    pub lead: String,
    /// Worker limits.
    pub limits: Limits,
    /// Team policy, with no named roles by default.
    pub options: TeamOptions,
    /// Optional application storage. Absent for local teams.
    pub memory_store: Option<TeamStoreOptions>,
    /// Optional message board binding. Requires a channel configuration.
    pub board_store: Option<TeamStoreOptions>,
    /// True when the host reuses the lead as the worker definition.
    pub generated: bool,
    /// Conversation to use for the lead. Defaults to the team id.
    pub lead_conversation_id: Option<String>,
    /// Callbacks for newly admitted workers, both absent by default.
    pub factories: WorkerFactories,
}

/// A named task. Worker names, dependencies and write scopes are checked at admission.
#[derive(Clone, Debug, Default)]
pub struct Task {
    /// Local worker address.
    pub name: String,
    /// Use this conversation identity for the worker. The team allocates a fresh one by default.
    pub conversation_id: Option<String>,
    /// Initial instructions delivered by the lead.
    pub task: String,
    /// Optional declared role. No role by default.
    pub role: Option<String>,
    /// Optional specialization appended to the worker template.
    pub specialty: Option<String>,
    /// Override the initial context for this task. None uses the role or team default.
    pub context: Option<SpawnContext>,
    /// Select a shared memory fork. Unset by default.
    pub fork: Option<SpawnFork>,
    /// Already admitted workers whose results are needed.
    pub depends_on: Vec<String>,
    /// Paths this worker intends to modify.
    pub writes: Vec<String>,
}

/// An address valid for a particular worker generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Member(MemberId, Generation);

impl Member {
    /// The permanent lead of this team.
    pub fn lead() -> Self {
        Self(MemberId::LEAD, Generation::default())
    }

    /// Whether two generations use the same session.
    pub fn same_session(self, other: Self) -> bool {
        self.0 == other.0
    }
}

/// Delivery to a local team session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    /// Commit to history without starting a new run.
    Quiet,
    /// Deliver to the current generation or wake an idle member.
    Wake,
}

struct Entry {
    name: String,
    instructions: String,
    boundary: usize,
}

/// A single-owner team. Only the host can start a ready member or return its receipts.
pub struct Team {
    cleanup: cleanup::Limits,
    state: JsonTeamSessions,
    factories: WorkerFactories,
    configured: BTreeMap<MemberId, factory::Configured>,
    join: join::Lead,
    entries: BTreeMap<MemberId, Entry>,
    lead_settings: RequestSettings,
    worker_settings: RequestSettings,
    hook_sources: (Option<String>, Option<String>),
}

impl From<ManagedFault> for Error {
    fn from(fault: ManagedFault) -> Self {
        match fault {
            ManagedFault::Wire(wire) => wire.into(),
            ManagedFault::Roster { code, message } | ManagedFault::Argument { code, message } => Self::Tool {
                code: code.into(),
                message,
            },
        }
    }
}

impl Team {
    /// Install both definitions and admit the lead.
    pub fn open(definitions: (&Definition, &Definition), settings: Settings, now: Moment) -> Result<Self, Error> {
        let source = |agent: &Definition| {
            crate::run_engine::session::lifecycle::instruction_id(&agent.id, agent.instructions.len())
                .map(str::to_owned)
        };
        let mut state = JsonTeamSessions::default();
        let name = settings.lead.clone();
        let factories = settings.factories;
        let cleanup = cleanup::Limits::new(&settings.id, &settings.options, settings.limits.worker_timeout_ms)?;
        let instructions = state.0.open_resident(definitions, settings, now)?;
        let entries = BTreeMap::from([(
            MemberId::LEAD,
            Entry {
                name,
                instructions,
                boundary: 0,
            },
        )]);
        Ok(Self {
            cleanup,
            state,
            factories,
            configured: BTreeMap::new(),
            entries,
            join: join::Lead::default(),
            lead_settings: definitions.0.into(),
            worker_settings: definitions.1.into(),
            hook_sources: (source(definitions.0), source(definitions.1)),
        })
    }

    /// Resolve a local address through the coordinator's current roster.
    pub fn member(&self, name: &str) -> Option<Member> {
        self.state
            .0
            .managed
            .as_ref()?
            .address(name)
            .map(|member| self.current(member))
    }

    /// Members in admission order, including the lead.
    pub fn members(&self) -> impl Iterator<Item = (Member, &str)> {
        self.entries
            .iter()
            .map(|(&id, entry)| (self.current(id), entry.name.as_str()))
    }

    fn current(&self, id: MemberId) -> Member {
        let generation = self
            .state
            .0
            .managed
            .as_ref()
            .and_then(|owner| owner.worker_generation(id));
        Member(id, generation.unwrap_or_default())
    }

    /// Current conversation identity, or None if the member has left the roster.
    pub fn conversation_id(&self, member: Member) -> Option<&str> {
        self.check(member).ok()?;
        self.state.0.managed.as_ref()?.conversation(member.0)
    }

    /// Reserve a worker, deliver its initial task and release eligible work.
    pub fn spawn(&mut self, task: Task, now: Moment) -> Result<(Member, Batch), Error> {
        if task
            .conversation_id
            .as_deref()
            .is_some_and(|id| !super::super::agent::options::creation::valid_id(id))
        {
            return Err(Error::config(
                crate::agent_definition::session_options::INVALID_CONVERSATION,
            ));
        }
        let request = SpawnRequest::resident(task);
        let opening = self.state.0.open_worker(request, now.into(), [false, false])?;
        let row = opening.into_reservation()?;
        let member = row.member;
        self.entries.insert(
            member,
            Entry {
                name: row.name,
                instructions: row.instructions,
                boundary: 0,
            },
        );
        self.state.0.removed.extend(row.removed);
        let batch = self.finish(batch::Output::default(), row.ready)?;
        Ok((self.current(member), batch))
    }

    /// Send from one local address to another and drain any resulting wakes.
    pub fn send(
        &mut self,
        addresses: (&str, &str),
        text: String,
        (delivery, now): (Delivery, Moment),
    ) -> Result<Batch, Error> {
        self.send_message(addresses, text.into(), (delivery, now))
            .map(|(_, batch)| batch)
    }

    /// Deliver text or blocks and return the receipt alongside any released worker effects.
    pub fn send_message(
        &mut self,
        addresses: (&str, &str),
        message: AgentMessage,
        (delivery, now): (Delivery, Moment),
    ) -> Result<(SendAgentMessageResult, Batch), Error> {
        let (receipt, ready) = self
            .state
            .resident_message(addresses, message, (delivery, now.into()))?;
        Ok((receipt, self.finish(batch::Output::default(), ready)?))
    }

    /// Snapshot of the retained local mailbox. Does not remove or acknowledge messages.
    pub fn messages(&self) -> Vec<AgentMessageRecord> {
        self.state
            .0
            .managed
            .as_ref()
            .map(|owner| owner.messages())
            .unwrap_or_default()
    }

    /// Wake a worker generation without delivering an additional message.
    pub fn wake(&mut self, member: Member, reason: TeamWakeReason, now: Moment) -> Result<Batch, Error> {
        self.check(member)?;
        let ready = self.state.0.wake_worker(member.0, reason, &now.into())?;
        self.finish(batch::Output::default(), ready)
    }

    /// Reserve a close before interrupting outstanding host work.
    pub fn begin_close(&mut self, member: Member) -> Result<(), Error> {
        self.check(member)?;
        self.state.0.begin_close_worker(member.0)?;
        Ok(())
    }

    /// Acknowledge cancellation and release the next workers in order.
    pub fn close(&mut self, member: Member, now: Moment) -> Result<Batch, Error> {
        self.check(member)?;
        let close = self.state.0.close_worker(member.0, &now.into(), false)?;
        self.finish(batch::Output::default(), close.ready)
    }

    /// Stop admission and reserve every outstanding worker.
    pub fn begin_dispose(&mut self, now: Moment) -> Result<(), Error> {
        self.state.0.begin_dispose(&now.into())?;
        Ok(())
    }

    /// Finish after the interrupted runs published their terminal packets.
    pub fn finish_dispose(&mut self, now: Moment) -> Result<(), Error> {
        self.state.0.finish_dispose(&now.into())?;
        self.configured.clear();
        self.entries.clear();
        Ok(())
    }

    fn check(&self, member: Member) -> Result<(), Error> {
        if self.entries.contains_key(&member.0) && self.current(member.0) == member {
            Ok(())
        } else {
            Err(WireFault::Run(Fault::CompletionOrder).into())
        }
    }
}

#[cfg(test)]
mod tests;

pub(crate) const WORKER_TIMEOUT_TEXT: &str = "The operation was aborted due to timeout";
pub(crate) const WORKER_TIMEOUT_CODE: &str = "TEAM_WORKER_TIMEOUT";

/// Cumulative usage for a team member, including runs preceding a wake.
#[derive(Clone, Debug)]
pub struct MemberUsage {
    /// Member address.
    pub name: String,
    /// Whether this member is still attached to the team.
    pub attached: bool,
    /// Number of runs recorded.
    pub runs: u64,
    /// Number of model calls recorded.
    pub model_calls: u64,
    /// Reported prompt, output and total token counts.
    pub usage: crate::run_engine::agent::Usage,
    /// Whether the provider supplied complete, valid usage.
    pub authoritative: bool,
}

impl Team {
    /// Usage in admission order, including members retained after a close.
    pub fn usage(&self) -> Vec<MemberUsage> {
        self.state
            .0
            .managed
            .as_ref()
            .map(|owner| owner.timeline.usage())
            .unwrap_or_default()
    }
}

/// The aggregate bill for the lead and all admitted members, including closed workers.
#[derive(Clone, Debug)]
pub struct TeamUsage {
    /// Reported counters across all completed and interrupted runs.
    pub usage: crate::run_engine::agent::Usage,
    /// True when every included attempt has complete provider accounting.
    /// If false, the known counters remain useful, but may omit charges.
    /// Do not use a partial total as the final price of the team's work.
    pub authoritative: bool,
}

impl Team {
    /// Account for each member once, even when a handle outlives its worker.
    pub fn total_usage(&self) -> TeamUsage {
        let report = self.state.0.managed.as_ref().and_then(|owner| owner.timeline.total());
        if let Some(report) = report {
            let (usage, authoritative) = report.counters();
            return TeamUsage { usage, authoritative };
        }
        let empty = crate::run_engine::usage::Usage::default().finish();
        TeamUsage {
            usage: (&empty.reported).into(),
            authoritative: empty.authoritative,
        }
    }
}

/// Recheck a wake after the host's idle barrier. The lead may have read its input in the meantime.
pub(crate) fn lead_wake_ready<E>(
    unanswered: bool,
    cancelled: impl FnOnce() -> Result<bool, E>,
    unavailable: impl FnOnce() -> Result<bool, E>,
) -> Result<bool, E> {
    Ok(unanswered && !cancelled()? && !unavailable()?)
}
