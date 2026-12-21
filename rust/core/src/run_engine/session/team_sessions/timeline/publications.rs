//! Hold timeline rows until the matching member step is published.
use super::super::mailbox::Record;
use crate::run_engine::{
    report::{OwnedUsageReport, Status as OperationStatus},
    session::Stamp,
};
use serde::Serialize;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(in crate::run_engine::session::team_sessions) enum WakeReason {
    Settlement,
    Synthesis,
    Host,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine::session::team_sessions) struct Activation {
    pub(in crate::run_engine::session::team_sessions) source: ActivationKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::run_engine::session::team_sessions) sender: Option<String>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(in crate::run_engine::session::team_sessions) enum ActivationKind {
    Initial,
    FollowUp,
    Message,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
pub(in crate::run_engine::session::team_sessions) enum WorkerStatus {
    Completed,
    Failed,
    Timeout,
    Cancelled,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
pub(in crate::run_engine::session::team_sessions) enum NoticeRoute {
    Injection,
    Mailbox,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
pub(in crate::run_engine::session::team_sessions) enum YieldReason {
    Workers,
    Host,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub(in crate::run_engine::session::team_sessions) enum SpawnRejection {
    Aborted,
    Capacity,
    Duplicate,
    Invalid,
    Setup,
}

impl SpawnRejection {
    pub(super) const fn code(self) -> &'static str {
        match self {
            Self::Aborted => "TEAM_SPAWN_ABORTED",
            Self::Capacity => "TEAM_WORKER_LIMIT",
            Self::Duplicate => "TEAM_WORKER_ALREADY_EXISTS",
            Self::Invalid => "TEAM_SPAWN_INVALID",
            Self::Setup => "TEAM_SPAWN_SETUP_FAILED",
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub(in crate::run_engine::session::team_sessions) enum Item {
    SpawnRequested {
        member: String,
        context: crate::run_engine::session::managed_request::Context,
    },
    SpawnAccepted {
        member: String,
    },
    SpawnRejected {
        member: String,
        reason: SpawnRejection,
        code: &'static str,
        busy: usize,
        preparing: usize,
        limit: usize,
    },
    #[serde(rename = "budget")]
    WorkerBudgetExhausted {
        member: String,
        budget: &'static str,
        action: &'static str,
        limit: usize,
    },
    #[serde(rename = "budget")]
    PeerBudget {
        member: String,
        budget: &'static str,
        action: &'static str,
        used: u64,
        limit: u64,
    },
    BoardOperation {
        member: String,
        task_id: String,
        operation: String,
        revision: u64,
        status: String,
    },
    SpawnFailed {
        member: String,
        reason: &'static str,
        code: &'static str,
    },
    MemberStarted {
        member: String,
        run_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        conversation_id: Option<String>,
        activation: Activation,
    },
    ModelRequested {
        member: String,
        run_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        conversation_id: Option<String>,
    },
    MemberSettled {
        member: String,
        run_id: String,
        status: OperationStatus,
        duration_ms: f64,
        usage: Box<OwnedUsageReport>,
    },
    WorkerSettled {
        member: String,
        status: WorkerStatus,
        #[serde(skip_serializing_if = "Option::is_none")]
        run_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        usage: Option<ReportUse>,
    },
    MemberClosed {
        member: String,
    },
    SlotReleased {
        member: String,
    },
    LeadReturned {
        member: String,
        busy: usize,
        preparing: usize,
    },
    TeamJoined {
        member: String,
        busy: usize,
        preparing: usize,
    },
    LeadYielded {
        member: String,
        reason: YieldReason,
    },
    WastedWake {
        member: String,
        reason: &'static str,
    },
    LeadWoken {
        member: String,
        reason: WakeReason,
    },
    NoticeDelivered {
        member: String,
        workers: Vec<String>,
        delivery: NoticeRoute,
    },
}

#[derive(Serialize)]
#[serde(untagged)]
pub(in crate::run_engine::session::team_sessions) enum ReportUse {
    Engine(Box<OwnedUsageReport>),
    Host(Box<serde_json::value::RawValue>),
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    sequence: u64,
    occurred_at: String,
    elapsed_ms: f64,
    #[serde(flatten)]
    item: Item,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine::session::team_sessions) struct Event<'a> {
    r#type: &'static str,
    schema_version: u8,
    team_id: &'a str,
    depth: u32,
    #[serde(flatten)]
    row: &'a Row,
}

enum Pending {
    Attached(serde_json::Value),
    Timeline(Row),
    Message(Record),
}

#[derive(Serialize)]
#[serde(untagged)]
enum Frame<'a> {
    Attached {
        r#type: &'static str,
        member: &'a serde_json::Value,
    },
    Timeline(Event<'a>),
    Message {
        r#type: &'static str,
        message: &'a Record,
    },
}

#[derive(Default)]
pub(super) struct Publications {
    enabled: bool,
    pending: Vec<Pending>,
}

impl Publications {
    pub(super) fn observing(&self) -> bool {
        self.enabled
    }

    pub(super) fn listen(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.pending.clear();
        }
    }

    pub(super) fn record(
        &mut self,
        (sequence, origin): (u64, f64),
        stamp: &Stamp,
        item: impl FnOnce() -> Option<Item>,
    ) {
        if self.enabled
            && let Some(item) = item()
        {
            self.pending.push(Pending::Timeline(Row {
                sequence,
                occurred_at: stamp.at.clone(),
                elapsed_ms: (stamp.monotonic_ms - origin).max(0.0),
                item,
            }));
        }
    }

    pub(super) fn attached(&mut self, member: serde_json::Value) {
        self.pending.push(Pending::Attached(member));
    }

    pub(super) fn message(&mut self, record: Record) {
        self.pending.push(Pending::Message(record));
    }

    pub(super) fn publish(&mut self, team_id: &str, depth: u32) -> Result<Option<String>, serde_json::Error> {
        if self.pending.is_empty() {
            return Ok(None);
        }
        let rows = std::mem::take(&mut self.pending);
        let events = rows
            .iter()
            .map(|pending| match pending {
                Pending::Timeline(row) => Frame::Timeline(Event {
                    r#type: "team-timeline",
                    schema_version: 1,
                    team_id,
                    depth,
                    row,
                }),
                Pending::Attached(member) => Frame::Attached {
                    r#type: "member-attached",
                    member,
                },
                Pending::Message(message) => Frame::Message {
                    r#type: "message-accepted",
                    message,
                },
            })
            .collect::<Vec<_>>();
        serde_json::to_string(&events).map(Some)
    }
}

use super::MemberId;
impl super::Timeline {
    pub(in crate::run_engine::session::team_sessions) fn model(&mut self, id: MemberId, stamp: &Stamp) {
        if id == MemberId::LEAD
            && matches!(
                self.pending_wake.take(),
                Some(WakeReason::Synthesis | WakeReason::Settlement)
            )
            && !self.new_information
        {
            self.emit_member(id, stamp, |member| {
                Some(Item::WastedWake {
                    member: member.name.clone(),
                    reason: "no-new-team-information",
                })
            });
        }
        if id == MemberId::LEAD {
            self.new_information = false;
        }
        if let Some(member) = self.members.get_mut(&id) {
            member.model_calls += 1;
            self.emit_member(id, stamp, |member| {
                member.last_run.as_ref().map(|run_id| Item::ModelRequested {
                    member: member.name.clone(),
                    run_id: run_id.clone(),
                    conversation_id: member.conversation_id.clone(),
                })
            });
        }
    }
}
