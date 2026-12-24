use super::super::host_member_outcome::{HostOutcome, HostReport, Status as OutcomeStatus};
use super::{ManagedMembers, Reason, SettlementId, Status, Worker, WorkerId, WorkerTerminal};
use crate::{agent_loop::run_errors, team::settlement_queue::Status as ReportStatus};
use serde::Serialize;
use serde_json::Value;

impl WorkerTerminal {
    pub(in crate::run_engine::session) fn outcome(&self) -> Value {
        if let Some(error) = &self.error {
            return serde_json::json!({"kind": "failed", "text": self.text, "message": error});
        }
        match &self.reason {
            Reason::Error { failure } => serde_json::json!({
                "kind": "failed", "text": self.text, "message": failure.message
            }),
            Reason::Aborted => serde_json::json!({
                "kind": "failed", "text": self.text, "message": "Agent run was aborted", "status": "cancelled"
            }),
            Reason::Completed | Reason::ConcludedByTool { .. } if self.completed => {
                serde_json::json!({"kind": "completed", "text": self.text})
            }
            Reason::MaxTokens | Reason::BudgetExhausted { .. } => {
                serde_json::json!({
                    "kind": "failed", "text": self.text, "message": "the model stopped at its configured limit"
                })
            }
            _ => serde_json::json!({"kind": "failed", "text": self.text, "message": run_errors::UNKNOWN}),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine::session) struct MemberView<'a> {
    name: &'a str,
    agent_id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    conversation_id: Option<&'a str>,
    kind: &'static str,
    role: &'static str,
    status: MemberStatus,
    deliveries: [&'static str; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    outcome: Option<PublicOutcome<'a>>,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum MemberStatus {
    Idle,
    Pending,
    Running,
    Failed,
}

#[derive(Serialize)]
#[serde(untagged)]
enum PublicOutcome<'a> {
    Host(&'a HostOutcome),
    Runtime(MemberOutcome<'a>),
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum MemberOutcome<'a> {
    Completed {
        text: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        structured: Option<&'a Value>,
    },
    Failed {
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<&'a str>,
        message: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        status: Option<OutcomeStatus>,
        #[serde(skip_serializing_if = "Option::is_none")]
        structured: Option<&'a Value>,
    },
}

impl<'a> MemberView<'a> {
    pub(in crate::run_engine::session) fn apply_host_outcome(&mut self, outcome: &'a HostOutcome) {
        self.error = outcome.error();
        self.outcome = Some(PublicOutcome::Host(outcome));
    }

    pub(in crate::run_engine::session) fn lead(
        (name, agent_id, conversation_id, description): (&'a str, &'a str, Option<&'a str>, Option<&'a str>),
        running: bool,
    ) -> Self {
        Self {
            name,
            agent_id,
            conversation_id,
            kind: "local",
            role: "lead",
            status: if running {
                MemberStatus::Running
            } else {
                MemberStatus::Idle
            },
            deliveries: ["quiet", "wakeup"],
            description,
            error: None,
            outcome: None,
        }
    }
}

impl Worker {
    pub(in crate::run_engine::session) fn has_host_outcome(&self) -> bool {
        self.host_outcome.is_some()
    }

    pub(in crate::run_engine::session) fn member_view(&self, include_outcome: bool) -> Option<MemberView<'_>> {
        let (name, agent_id, conversation_id) = self.registration.identity();
        let status = match self.status {
            Status::Completed => MemberStatus::Idle,
            Status::Pending => MemberStatus::Pending,
            Status::Running => MemberStatus::Running,
            Status::Failed => MemberStatus::Failed,
            Status::Closed => return None,
        };
        let error = self.error.as_deref();
        let outcome = self.runtime_outcome();
        Some(MemberView {
            name,
            agent_id,
            conversation_id: Some(conversation_id),
            role: "peer",
            kind: "local",
            status,
            deliveries: ["quiet", "wakeup"],
            description: self.registration.specialty.as_deref(),
            error: self.host_outcome.as_ref().map_or(error, HostOutcome::error),
            outcome: include_outcome
                .then(|| {
                    self.host_outcome
                        .as_ref()
                        .map(PublicOutcome::Host)
                        .or(outcome.map(PublicOutcome::Runtime))
                })
                .flatten(),
        })
    }

    fn runtime_outcome(&self) -> Option<MemberOutcome<'_>> {
        let result = self.result.as_ref();
        if let Some(message) = self.error.as_deref() {
            return Some(MemberOutcome::Failed {
                text: result.map(|result| result.text.as_str()),
                message,
                status: self.failure_status,
                structured: result.and_then(|result| result.structured.as_ref()),
            });
        }
        result.map(|result| MemberOutcome::Completed {
            text: &result.text,
            structured: result.structured.as_ref(),
        })
    }

    pub(in crate::run_engine::session) fn retained_page(
        &self,
        args: &Value,
    ) -> Result<Value, crate::io::bridge::policy::Fault> {
        let (name, agent_id, conversation_id) = self.registration.identity();
        let status = match self.status {
            Status::Completed | Status::Closed => "idle",
            Status::Pending => "pending",
            Status::Running => "running",
            Status::Failed => "failed",
        };
        let mut member = serde_json::Map::from_iter([
            ("name".into(), serde_json::json!(name)),
            ("agentId".into(), serde_json::json!(agent_id)),
            ("conversationId".into(), serde_json::json!(conversation_id)),
            ("kind".into(), serde_json::json!("local")),
            ("role".into(), serde_json::json!("peer")),
            ("status".into(), serde_json::json!(status)),
            ("deliveries".into(), serde_json::json!(["quiet", "wakeup"])),
        ]);
        if let Some(specialty) = &self.registration.specialty {
            member.insert("description".into(), serde_json::json!(specialty));
        }
        if let Some(outcome) = &self.host_outcome {
            if let Some(error) = outcome.error() {
                member.insert("error".into(), serde_json::json!(error));
            }
            return outcome.page(args, Value::Object(member));
        }
        let outcome = serde_json::to_value(self.runtime_outcome())
            .map_err(|error| crate::io::bridge::policy::Fault::new("Error", error.to_string()))?;
        let structured = self.result.as_ref().and_then(|result| result.structured.as_ref());
        crate::team::result_page::render_value(args, &outcome, Value::Object(member), structured)
    }
}

impl ManagedMembers {
    pub(in crate::run_engine::session) fn take_host_result(
        &mut self,
        worker: WorkerId,
        sender: u32,
        budget: f64,
    ) -> serde_json::Result<HostReport> {
        let Ok(worker) = self.worker_mut(worker) else {
            return Ok(HostReport::Missing);
        };
        let Some(outcome) = worker.host_outcome.as_mut() else {
            return Ok(HostReport::Missing);
        };
        outcome
            .take_report(sender, worker.registration.name(), budget)
            .map(|row| row.map_or(HostReport::Claimed, HostReport::Available))
    }

    pub(in crate::run_engine::session) fn result(&self, id: WorkerId) -> Option<&impl Serialize> {
        self.worker(id)
            .and_then(|worker| worker.result.as_ref())
            .or_else(|| self.archive.by_id(id).and_then(|worker| worker.result.as_ref()))
    }

    pub(in crate::run_engine::session) fn render_wait_report(
        &self,
        id: WorkerId,
        budget: f64,
    ) -> serde_json::Result<Option<Value>> {
        let Some(worker) = self.worker(id) else {
            return Ok(None);
        };
        let status = match worker.status {
            Status::Pending | Status::Running | Status::Closed => return Ok(None),
            Status::Completed => ReportStatus::Completed,
            Status::Failed => ReportStatus::Failed,
        };
        let (text, structured) = worker
            .result
            .as_ref()
            .map_or(("", None), |result| (result.text.as_str(), result.structured.as_ref()));
        crate::team::settlement_queue::model_report(
            worker.registration.name(),
            status,
            (text, worker.error.as_deref(), structured),
            budget,
        )
        .map(Some)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ResultRecord {
    #[serde(skip)]
    pub(super) receipt: SettlementId,
    pub(super) worker: String,
    pub(super) agent_id: String,
    pub(super) conversation_id: String,
    pub(super) text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) structured: Option<Value>,
    pub(super) succeeded: bool,
}
