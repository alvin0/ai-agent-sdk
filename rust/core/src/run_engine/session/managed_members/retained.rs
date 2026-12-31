use super::super::host_member_outcome::{HostOutcome, HostReport, Status as OutcomeStatus};
use super::{ManagedMembers, Reason, SettlementId, Status, Worker, WorkerId, WorkerTerminal};
use crate::team::settlement_queue::Status as ReportStatus;
use serde::Serialize;
use serde_json::Value;

impl WorkerTerminal {
    /// Whether the caller of the run gets a response. An error or a stop rejects the run.
    pub(in crate::run_engine::session) fn resolved(&self) -> bool {
        self.error.is_none() && !matches!(self.reason, Reason::Error { .. } | Reason::Aborted)
    }

    /// Whether the run gave its caller a response. One with a failed model call does, a stopped one does not.
    pub(in crate::run_engine::session) fn returned(&self) -> bool {
        self.error.is_none() && !matches!(self.reason, Reason::Aborted)
    }

    pub(in crate::run_engine::session) fn failure(&self) -> Option<String> {
        self.error.clone().or_else(|| match self.reason {
            Reason::Aborted => Some("Agent run was aborted".into()),
            _ => self.refused(),
        })
    }

    pub(in crate::run_engine::session) fn outcome(&self) -> Value {
        let mut outcome = serde_json::Map::new();
        let Some(message) = self.failure() else {
            outcome.insert("kind".into(), "completed".into());
            outcome.insert("text".into(), self.text.as_str().into());
            outcome.extend(self.structured.clone().map(|value| ("structured".into(), value)));
            return Value::Object(outcome);
        };
        outcome.insert("kind".into(), "failed".into());
        outcome.insert("message".into(), message.into());
        if self.resolved() {
            outcome.extend(self.structured.clone().map(|value| ("structured".into(), value)));
            if !self.text.is_empty() {
                outcome.insert("text".into(), self.text.as_str().into());
            }
        }
        if matches!(self.reason, Reason::Aborted) {
            outcome.insert("status".into(), "cancelled".into());
        }
        Value::Object(outcome)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine::session) struct MemberView<'a> {
    name: &'a str,
    agent_id: &'a str,
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    conversation_id: Option<&'a str>,
    role: &'static str,
    status: MemberStatus,
    protocol: &'static str,
    deliveries: [&'static str; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    outcome: Option<PublicOutcome<'a>>,
}

mod attachments;
pub use attachments::AgentTeamMember;

/// Availability at member attachment.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MemberStatus {
    /// Waiting for input.
    Idle,
    /// Awaiting admission.
    Pending,
    /// Working.
    Running,
    /// Unavailable after failure.
    Failed,
}

#[derive(Serialize)]
#[serde(untagged)]
enum PublicOutcome<'a> {
    Host(&'a HostOutcome),
    Runtime(MemberOutcome<'a>),
    Lead(Value),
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
        message: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        status: Option<OutcomeStatus>,
        #[serde(skip_serializing_if = "Option::is_none")]
        structured: Option<&'a Value>,
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<&'a str>,
    },
}

impl<'a> MemberView<'a> {
    pub(in crate::run_engine::session) fn apply_host_outcome(&mut self, outcome: &'a HostOutcome) {
        self.outcome = Some(PublicOutcome::Host(outcome));
    }

    pub(in crate::run_engine::session) fn apply_run_outcome(&mut self, outcome: &WorkerTerminal) {
        self.outcome = Some(PublicOutcome::Lead(outcome.outcome()));
    }

    pub(in crate::run_engine::session) fn lead(
        identity: (&'a str, &'a str, Option<&'a str>, Option<&'a str>),
        (running, error): (bool, Option<&'a str>),
    ) -> Self {
        Self::attached(
            identity,
            crate::run_engine::resident::TeamRole::Lead,
            (running, false, error),
        )
    }

    pub(in crate::run_engine::session) fn attached(
        (name, agent_id, conversation_id, description): (&'a str, &'a str, Option<&'a str>, Option<&'a str>),
        role: crate::run_engine::resident::TeamRole,
        (running, pending, error): (bool, bool, Option<&'a str>),
    ) -> Self {
        use crate::run_engine::resident::TeamRole;
        Self {
            name,
            agent_id,
            conversation_id,
            kind: "local",
            role: match role {
                TeamRole::Lead => "lead",
                TeamRole::Peer => "peer",
            },
            status: match (error, running) {
                (None, _) if pending => MemberStatus::Pending,
                (Some(_), _) => MemberStatus::Failed,
                (None, true) => MemberStatus::Running,
                (None, false) => MemberStatus::Idle,
            },
            protocol: "in-process",
            deliveries: ["quiet", "wakeup"],
            description,
            error,
            outcome: None,
        }
    }
}

/// The public view of a worker. The model reads its fields in this order.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WorkerView<'a> {
    name: &'a str,
    agent_id: &'a str,
    conversation_id: &'a str,
    task: &'a str,
    status: Status,
    context: crate::run_engine::session::managed_request::Context,
    depends_on: &'a [String],
    writes: &'a [String],
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<&'a str>,
    #[serde(skip_serializing_if = "<[String]>::is_empty")]
    warnings: &'a [String],
    #[serde(skip_serializing_if = "Option::is_none")]
    specialty: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<&'a ResultRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<&'a str>,
}

impl Serialize for Worker {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let row = &self.registration;
        let (status, result, error) = match self.late_answer() {
            Some(previous) => (previous.status, previous.result.as_ref(), previous.error.as_deref()),
            None => (self.status, self.result.as_ref(), self.error.as_deref()),
        };
        WorkerView {
            name: &row.name,
            agent_id: &row.agent_id,
            conversation_id: &row.conversation_id,
            task: &row.task,
            status,
            context: row.context,
            depends_on: &row.depends_on,
            writes: &row.writes,
            role: row.role.as_deref(),
            warnings: &self.warnings,
            specialty: row.specialty.as_deref(),
            result,
            error,
        }
        .serialize(serializer)
    }
}

impl Worker {
    pub(in crate::run_engine::session) fn has_host_outcome(&self) -> bool {
        self.host_outcome.is_some()
    }

    pub(in crate::run_engine::session) fn member_view(&self, include_outcome: bool) -> Option<MemberView<'_>> {
        (!matches!(self.status, Status::Closed)).then(|| self.view(include_outcome))
    }

    /// The view of a worker that has just joined. Its first run is not a fact of the roster yet.
    pub(in crate::run_engine::session) fn attached_view(&self) -> MemberView<'_> {
        MemberView {
            status: MemberStatus::Idle,
            ..self.view(false)
        }
    }

    fn view(&self, include_outcome: bool) -> MemberView<'_> {
        let (name, agent_id, conversation_id) = self.registration.identity();
        let outcome = self.runtime_outcome();
        let error = match (&self.host_outcome, &outcome) {
            (Some(outcome), _) => outcome.error(),
            (None, Some(MemberOutcome::Failed { message, .. })) => Some(*message),
            (None, _) => None,
        };
        // A member that failed is shown so until its next run has succeeded.
        let status = match self.status {
            Status::Pending => MemberStatus::Pending,
            Status::Closed => MemberStatus::Idle,
            _ if error.is_some() => MemberStatus::Failed,
            Status::Running => MemberStatus::Running,
            Status::Completed | Status::Failed => MemberStatus::Idle,
        };
        MemberView {
            name,
            agent_id,
            conversation_id: Some(conversation_id),
            role: "peer",
            kind: "local",
            status,
            protocol: "in-process",
            deliveries: ["quiet", "wakeup"],
            description: self.registration.specialty.as_deref(),
            error,
            outcome: include_outcome
                .then(|| {
                    self.host_outcome
                        .as_ref()
                        .map(PublicOutcome::Host)
                        .or(outcome.map(PublicOutcome::Runtime))
                })
                .flatten(),
        }
    }

    /// What the last finished run has reached. A later run does not hide it.
    fn runtime_outcome(&self) -> Option<MemberOutcome<'_>> {
        let (result, error, failure_status) = match self.last_run() {
            Some(previous) => (&previous.result, &previous.error, previous.failure_status),
            None => (&self.result, &self.error, self.failure_status),
        };
        let result = result.as_ref();
        if let Some(message) = error.as_deref() {
            return Some(MemberOutcome::Failed {
                text: result
                    .map(|result| result.text.as_str())
                    .filter(|text| !text.is_empty()),
                message,
                status: failure_status,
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
        let unreadable = |error: serde_json::Error| crate::io::bridge::policy::Fault::new("Error", error.to_string());
        let member = serde_json::to_value(self.view(false)).map_err(unreadable)?;
        if let Some(outcome) = &self.host_outcome {
            return outcome.page(args, member);
        }
        let outcome = serde_json::to_value(self.runtime_outcome()).map_err(unreadable)?;
        let result = self.last_run().map_or(&self.result, |previous| &previous.result);
        let structured = result.as_ref().and_then(|result| result.structured.as_ref());
        crate::team::result_page::render_value(args, &outcome, member, structured)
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
        self.kept_result(id)
    }

    /// Which run has given the result that a caller reads now.
    pub(in crate::run_engine::session) fn result_receipt(&self, id: WorkerId) -> Option<SettlementId> {
        self.kept_result(id).map(|result| result.receipt)
    }

    fn kept_result(&self, id: WorkerId) -> Option<&ResultRecord> {
        let worker = self.worker(id).or_else(|| self.archive.by_id(id))?;
        worker.result.as_ref().or_else(|| worker.last_run()?.result.as_ref())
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
            Status::Failed if matches!(worker.failure_status, Some(OutcomeStatus::Timeout)) => ReportStatus::Timeout,
            Status::Failed => ReportStatus::Failed,
        };
        let (text, structured) = worker
            .result
            .as_ref()
            .map_or(("", None), |result| (result.text.as_str(), result.structured.as_ref()));
        crate::team::settlement_queue::wait_row(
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
    pub(super) succeeded: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) structured: Option<Value>,
}
