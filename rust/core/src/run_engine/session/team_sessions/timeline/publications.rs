//! Hold timeline rows until the matching member step is published.
use super::super::mailbox::Record;
use super::super::resident::AgentTeamMember;
use super::{MemberId, WakeReason, activation::Activation};
use crate::run_engine::{
    report::{OwnedUsageReport, Status as OperationStatus},
    session::Stamp,
};
use serde::Serialize;
use std::collections::BTreeMap;

mod items;
mod subscription;
pub use items::{Item, NoticeRoute, SpawnRejection, WorkerStatus, YieldReason};
pub use subscription::{TeamSettlementUsage, TeamTimelineEvent};

#[derive(Debug, Serialize)]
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
    #[serde(flatten)]
    ancestry: &'a super::observe::Ancestry,
    #[serde(flatten)]
    row: &'a Row,
}

enum Pending {
    Attached(AgentTeamMember),
    Timeline(Row),
    Message(Record),
}

#[derive(Serialize)]
#[serde(untagged)]
enum Frame<'a> {
    Attached {
        r#type: &'static str,
        member: &'a AgentTeamMember,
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
    /// The tasks of the workers that have not joined the team yet.
    tasks: BTreeMap<MemberId, Record>,
}

impl Publications {
    pub(super) fn observing(&self) -> bool {
        self.enabled
    }

    pub(super) fn listen(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.pending.clear();
            self.tasks.clear();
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

    pub(super) fn attached(&mut self, member: AgentTeamMember) {
        self.pending.push(Pending::Attached(member));
    }

    pub(super) fn message(&mut self, record: Record) {
        self.pending.push(Pending::Message(record));
    }

    pub(super) fn hold_task(&mut self, id: MemberId, record: Record) {
        self.tasks.insert(id, record);
    }

    pub(super) fn joined(&mut self, id: MemberId, member: AgentTeamMember) {
        self.attached(member);
        if let Some(task) = self.tasks.remove(&id) {
            self.message(task);
        }
    }

    pub(super) fn rejected(&mut self, id: MemberId) {
        self.tasks.remove(&id);
    }

    pub(super) fn publish(
        &mut self,
        team_id: &str,
        ancestry: &super::observe::Ancestry,
    ) -> Result<Option<String>, serde_json::Error> {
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
                    ancestry,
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
            if self.accepted.iter().any(|(accepted, _)| *accepted == id) {
                self.first_requests.push((id, stamp.clone()));
            } else {
                self.model_requested(id, stamp);
            }
        }
    }

    pub(super) fn model_requested(&mut self, id: MemberId, stamp: &Stamp) {
        self.emit_member(id, stamp, |member| {
            member.last_run.as_ref().map(|run_id| Item::ModelRequested {
                member: member.name.clone(),
                run_id: run_id.clone(),
                conversation_id: member.conversation_id.clone(),
            })
        });
    }
}
