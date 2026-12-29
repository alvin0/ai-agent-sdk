//! Completed usage and live member metadata stay with the team handle.
mod activation;
mod budget;
mod ending;
mod observe;
mod publications;
mod resident;
mod spawns;
use super::MemberId;
use super::progress::{
    Frame, Stop, Targets,
    projection::{Activity, Event, Header, Row},
};
use crate::run_engine::{
    Reason,
    report::{OwnedUsageReport, RunReport, Status as OperationStatus},
    session::{Stamp, managed_queue::Status, managed_request::Context},
    wire::{WireFault, encode},
};
pub(super) use activation::WakeReason;
pub(super) use budget::BudgetEvent;
pub(super) use publications::{Item, NoticeRoute, SpawnRejection, WorkerStatus, YieldReason};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Timeline {
    pub(super) ancestry: observe::Ancestry,
    members: BTreeMap<MemberId, Box<Member>>,
    retired: Option<Box<OwnedUsageReport>>,
    sequence: u64,
    origin: f64,
    publication: publications::Publications,
    pending_wake: Option<WakeReason>,
    activations: BTreeMap<MemberId, activation::Activation>,
    new_information: bool,
    /// Accepted spawns whose first runs started since the last publication.
    accepted: Vec<(MemberId, Stamp)>,
    first_requests: Vec<(MemberId, Stamp)>,
    pending_releases: Vec<MemberId>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot<'a> {
    schema_version: u8,
    team_id: &'a str,
    #[serde(flatten)]
    ancestry: &'a observe::Ancestry,
    sequence: u64,
    occurred_at: &'a str,
    elapsed_ms: f64,
    members: Vec<&'a Member>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Member {
    name: String,
    agent_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    conversation_id: Option<String>,
    role: Role,
    attached: bool,
    status: State,
    attached_at: String,
    duration_ms: f64,
    #[serde(skip)]
    started_ms: Option<f64>,
    #[serde(skip)]
    settled_ms: Option<f64>,
    model_calls: u64,
    #[serde(skip)]
    last_run: Option<String>,
    #[serde(skip)]
    model_followup: bool,
    /// The worker has given its slot back. A run for the input of a model takes no new one.
    #[serde(skip)]
    slot_released: bool,
    #[serde(skip)]
    last_settlement: Option<(Option<String>, bool)>,
    #[serde(skip)]
    spawn: Context,
    #[serde(skip)]
    admission: spawns::Admission,
    /// The spawn was accepted, and its first run is about to start.
    #[serde(skip)]
    starts: bool,
    #[serde(skip)]
    last_run_usage: Option<OwnedUsageReport>,
    runs: u64,
    active_runs: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    started_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    settled_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    usage: Option<OwnedUsageReport>,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Role {
    Lead,
    Peer,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum State {
    Pending,
    Idle,
    Running,
    Completed,
    Failed,
    Cancelled,
    Timeout,
    Unknown,
}

impl State {
    const fn label(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Idle => "idle",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Timeout => "timeout",
            Self::Unknown => "unknown",
        }
    }
}

pub(super) struct MemberIdentity<'a> {
    pub(super) name: &'a str,
    pub(super) agent_id: &'a str,
    pub(super) conversation_id: Option<&'a str>,
}

pub(in crate::run_engine) struct Terminal {
    at: String,
    ms: f64,
    status: OperationStatus,
    usage: OwnedUsageReport,
    /// The budget that ended the run.
    pub(super) budget: Option<&'static str>,
    pub(super) yielded: bool,
}

impl Terminal {
    pub(in crate::run_engine::session) fn refused(report: &serde_json::Value, aborted: bool) -> Option<Self> {
        use crate::run_engine::{report::UsageReport, usage::Usage};
        // No model or tool has run at admission.
        Some(Self {
            at: report.get("endedAt")?.as_str()?.to_owned(),
            ms: report.get("durationMs")?.as_f64()?,
            status: if aborted {
                OperationStatus::Aborted
            } else {
                OperationStatus::Error
            },
            usage: UsageReport::new(&Usage::default().finish(), &[]).to_team_report(),
            budget: None,
            yielded: false,
        })
    }

    pub(super) fn aborted(&self) -> bool {
        matches!(self.status, OperationStatus::Aborted)
    }

    pub(in crate::run_engine) fn new(report: &RunReport<'_>, (reason, yielded): (&Reason, bool)) -> Self {
        Self {
            at: report.ended_at.into(),
            ms: report.duration_ms,
            status: report.status,
            usage: report.usage.to_team_report(),
            budget: reason.budget(),
            yielded,
        }
    }
}

impl Timeline {
    pub(super) fn new(origin: f64) -> Self {
        Self {
            members: BTreeMap::new(),
            retired: None,
            sequence: 0,
            origin,
            ancestry: observe::Ancestry::default(),
            publication: publications::Publications::default(),
            pending_wake: None,
            activations: BTreeMap::new(),
            new_information: true,
            accepted: Vec::new(),
            first_requests: Vec::new(),
            pending_releases: Vec::new(),
        }
    }

    pub(super) fn attach(&mut self, id: MemberId, identity: MemberIdentity<'_>, (role, at): (Role, &str)) {
        let status = match role {
            Role::Lead => State::Idle,
            Role::Peer => State::Pending,
        };
        self.retire_name(identity.name);
        self.members.insert(
            id,
            Box::new(Member {
                name: identity.name.into(),
                agent_id: identity.agent_id.into(),
                conversation_id: identity.conversation_id.map(str::to_owned),
                role,
                status,
                attached: true,
                attached_at: at.into(),
                started_at: None,
                settled_at: None,
                duration_ms: 0.0,
                started_ms: None,
                settled_ms: None,
                model_calls: 0,
                last_run: None,
                model_followup: false,
                slot_released: false,
                last_settlement: None,
                spawn: Context::default(),
                admission: spawns::Admission::Unregistered,
                starts: false,
                last_run_usage: None,
                runs: 0,
                active_runs: 0,
                usage: None,
            }),
        );
    }

    pub(super) fn finish(&mut self, id: MemberId, terminal: Terminal, stamp: &Stamp) {
        // Disposal may have settled this run before the producer acknowledged cancellation.
        if self
            .members
            .get(&id)
            .is_some_and(|member| !member.attached && member.active_runs == 0)
        {
            return;
        }
        let listening = self.observing();
        self.emit_member(id, stamp, |member| {
            member.last_run.as_ref().map(|run_id| Item::MemberSettled {
                member: member.name.clone(),
                run_id: run_id.clone(),
                status: terminal.status,
                duration_ms: terminal.ms,
                usage: Box::new(terminal.usage.clone()),
            })
        });
        if let Some(member) = self.members.get_mut(&id) {
            member.settled_at = Some(terminal.at);
            member.settled_ms = Some(stamp.monotonic_ms);
            member.status = match terminal.status {
                OperationStatus::Success => State::Idle,
                OperationStatus::Aborted => State::Cancelled,
                OperationStatus::Unknown => State::Unknown,
                OperationStatus::Error | OperationStatus::Rejected => State::Failed,
            };
            member.active_runs = member.active_runs.saturating_sub(1);
            member.duration_ms += terminal.ms;
            if listening {
                member.last_run_usage = Some(terminal.usage.clone());
            }
            if let Some(usage) = &mut member.usage {
                usage.merge(terminal.usage);
            } else {
                member.usage = Some(terminal.usage);
            }
        }
    }

    pub(super) fn preparing_workers(&self) -> usize {
        self.members
            .values()
            .filter(|member| member.attached && member.admission == spawns::Admission::Preparing)
            .count()
    }

    pub(super) fn worker_settled(&mut self, id: MemberId, (status, timed_out): (Status, bool)) {
        let Some(member) = self.members.get_mut(&id) else {
            return;
        };
        member.status = match status {
            Status::Pending => State::Pending,
            Status::Running => State::Running,
            Status::Completed => State::Completed,
            Status::Failed if timed_out => State::Timeout,
            Status::Failed => State::Failed,
            Status::Closed => State::Cancelled,
        };
    }

    pub(super) fn pending_activation(&mut self, id: MemberId, model_followup: bool) {
        if let Some(member) = self.members.get_mut(&id) {
            member.status = State::Pending;
            member.model_followup = model_followup;
            member.slot_released &= model_followup;
            member.last_run_usage = None;
        }
    }

    pub(super) fn detached(&self, id: MemberId) -> bool {
        self.members.get(&id).is_some_and(|member| !member.attached)
    }

    pub(super) fn detach(&mut self, id: MemberId) {
        if let Some(member) = self.members.get_mut(&id) {
            member.attached = false;
        }
    }

    pub(super) fn set_agent(&mut self, id: MemberId, agent: &str) {
        if let Some(member) = self.members.get_mut(&id) {
            agent.clone_into(&mut member.agent_id);
        }
    }

    pub(super) fn record(&mut self) {
        self.sequence = self.sequence.saturating_add(1);
    }

    pub(super) fn progress_targets(&self, targets: &Targets) -> Vec<&str> {
        match targets {
            Targets::Everyone => self
                .members
                .iter()
                .filter(|(id, member)| **id != MemberId::LEAD && member.attached)
                .map(|(_, member)| member.name.as_str())
                .collect(),
            Targets::Selected(ids) => ids
                .iter()
                .filter_map(|id| self.members.get(id).map(|member| member.name.as_str()))
                .collect(),
        }
    }

    pub(super) fn progress_event<'a>(
        &'a self,
        (team_id, lead): (&'a str, &'a str),
        (frame, reason): (&Frame, Option<Stop>),
        (stamp, activity): (&'a Stamp, &'a Activity),
    ) -> Event<'a, Member> {
        let selected = match &frame.targets {
            Targets::Everyone => None,
            Targets::Selected(ids) => Some(ids.iter().copied().collect::<BTreeSet<_>>()),
        };
        let rows = self.members.iter().filter_map(|(&id, member)| {
            let report = selected
                .as_ref()
                .map_or(id != MemberId::LEAD && member.attached, |ids| ids.contains(&id));
            if !report {
                return None;
            }
            let end = member.settled_ms.unwrap_or(stamp.monotonic_ms);
            let elapsed_ms = member.started_ms.map_or(0.0, |start| (end - start).max(0.0));
            Some(Row {
                id,
                snapshot: member.as_ref(),
                name: &member.name,
                status: member.status.label(),
                elapsed_ms,
                model_calls: member.model_calls,
            })
        });
        activity.event(
            Header {
                team_id,
                lead,
                schedule: frame.schedule,
                reason,
                occurred_at: &stamp.at,
                elapsed_ms: (stamp.monotonic_ms - frame.started_ms).max(0.0),
                reports_sent: frame.reports_sent,
                targets: self.progress_targets(&frame.targets),
            },
            rows,
        )
    }

    pub(super) fn snapshot(&self, team_id: &str, stamp: &Stamp) -> Result<String, WireFault> {
        encode(&Snapshot {
            schema_version: 1,
            team_id,
            ancestry: &self.ancestry,
            occurred_at: &stamp.at,
            sequence: self.sequence,
            elapsed_ms: (stamp.monotonic_ms - self.origin).max(0.0),
            members: self.members.values().map(Box::as_ref).collect(),
        })
    }
}
