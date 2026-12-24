//! Public worker records derived from Rust admission, readiness, and settlement.
mod archive;
mod batch;
pub(super) mod dependencies;
mod followup;
mod retained;
mod settlement;
use super::host_member_outcome::HostOutcome;
use super::{
    managed_queue::{AdmissionKind, AdmissionPlan, Fault, ManagedQueue, Status, WorkerId},
    managed_request::{Context, Resolved},
};
pub(super) use followup::{Followup, Generation};
pub(super) use retained::MemberView;
use retained::ResultRecord;

use crate::{run_engine::Reason, team::settlement_queue::SettlementId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub(super) struct WorkerTerminal {
    pub(super) reason: Reason,
    /// The message of the error that the run ended with.
    pub(super) error: Option<String>,
    pub(super) text: String,
    pub(super) completed: bool,
    pub(super) yielded: bool,
    pub(super) timeout_ms: Option<u32>,
    pub(super) structured: Option<Value>,
}

impl Registration {
    pub(super) fn resolved(&self) -> Resolved {
        Resolved {
            name: self.name.clone(),
            task: self.task.clone(),
            specialty: self.specialty.clone(),
            context: self.context,
            role: self.role.clone(),
            depends_on: self.depends_on.clone(),
            writes: self.writes.clone(),
        }
    }

    pub(super) fn from_resolved(request: Resolved, conversation_id: String) -> Self {
        let Resolved {
            name,
            task,
            specialty,
            context,
            role,
            depends_on,
            writes,
        } = request;
        Self {
            agent_id: name.clone(),
            name,
            conversation_id,
            task,
            specialty,
            context,
            role,
            depends_on,
            writes,
        }
    }

    pub(super) fn identity(&self) -> (&str, &str, &str) {
        (&self.name, &self.agent_id, &self.conversation_id)
    }

    pub(super) fn name(&self) -> &str {
        &self.name
    }

    pub(super) const fn context(&self) -> Context {
        self.context
    }

    pub(super) fn writes(&self) -> &[String] {
        &self.writes
    }

    pub(super) fn role(&self) -> Option<&str> {
        self.role.as_deref()
    }

    pub(super) fn task(&self) -> &str {
        &self.task
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Registration {
    name: String,
    agent_id: String,
    conversation_id: String,
    task: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    specialty: Option<String>,
    context: Context,
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<String>,
    #[serde(default)]
    depends_on: Vec<String>,
    #[serde(default)]
    writes: Vec<String>,
}

#[derive(Clone, Copy, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(super) enum ScopePolicy {
    #[default]
    Reject,
    Warn,
    Off,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Worker {
    #[serde(flatten)]
    registration: Registration,
    status: Status,
    #[serde(skip)]
    closing: Option<Status>,
    #[serde(skip)]
    host_outcome: Option<HostOutcome>,
    #[serde(skip)]
    failure_status: Option<super::host_member_outcome::Status>,
    #[serde(skip)]
    dependencies: dependencies::Commissioned,
    #[serde(skip)]
    evidence: dependencies::Watchers,
    #[serde(skip)]
    generation: Generation,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    warnings: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<ResultRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

pub(super) struct ManagedMembers {
    queue: ManagedQueue,
    records: BTreeMap<WorkerId, Worker>,
    archive: archive::Archive,
    require_worker_text: bool,
    scopes: ScopePolicy,
}

impl ManagedMembers {
    pub(super) fn new(
        (active, queued): (usize, usize),
        require_worker_text: bool,
        scopes: ScopePolicy,
    ) -> Result<Self, Fault> {
        Ok(Self {
            queue: ManagedQueue::new(active, queued)?,
            records: BTreeMap::new(),
            archive: archive::Archive::default(),
            require_worker_text,
            scopes,
        })
    }

    pub(super) fn admit(&mut self, registration: Registration, kind: AdmissionKind) -> Result<WorkerId, Fault> {
        let plan = self
            .queue
            .plan(registration.name.clone(), &registration.depends_on, kind)?;
        let warnings = self.check_scopes(&registration, &plan)?;
        self.commit_registration(registration, plan, warnings)
    }

    fn commit_registration(
        &mut self,
        registration: Registration,
        plan: AdmissionPlan,
        warnings: Vec<String>,
    ) -> Result<WorkerId, Fault> {
        let commissioned_dependencies = registration
            .depends_on
            .iter()
            .map(|name| {
                self.queue
                    .lookup(name)
                    .ok_or_else(|| Fault::UnknownDependency(name.clone()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let dependencies = self.commission(commissioned_dependencies)?;
        let id = self.queue.commit(plan)?;
        self.records.insert(
            id,
            Worker {
                registration,
                status: Status::Pending,
                closing: None,
                dependencies,
                evidence: dependencies::Watchers::default(),
                generation: Generation::default(),
                warnings,
                host_outcome: None,
                failure_status: None,
                result: None,
                error: None,
            },
        );
        Ok(id)
    }

    fn check_scopes(&self, request: &Registration, plan: &AdmissionPlan) -> Result<Vec<String>, Fault> {
        let ancestors = self.queue.ancestors(plan);
        self.scope_matches(
            request,
            self.records
                .iter()
                .filter(|(id, row)| !ancestors.contains(id) && matches!(row.status, Status::Pending | Status::Running))
                .map(|(_, worker)| &worker.registration),
        )
    }

    fn scope_matches<'a>(
        &self,
        request: &Registration,
        active: impl Iterator<Item = &'a Registration>,
    ) -> Result<Vec<String>, Fault> {
        if self.scopes == ScopePolicy::Off || request.writes.is_empty() {
            return Ok(Vec::new());
        }
        let mut warnings = Vec::new();
        for other in active {
            let conflicts = request
                .writes
                .iter()
                .filter(|scope| other.writes.iter().any(|other| scopes_overlap(scope, other)))
                .map(String::as_str)
                .collect::<Vec<_>>();
            if conflicts.is_empty() {
                continue;
            }
            let name = other.name.as_str();
            let detail = format!("'{name}' also writes {}", conflicts.join(", "));
            if self.scopes == ScopePolicy::Reject {
                return Err(Fault::WriteScopeConflict(format!(
                    "worker '{}' would write files another running worker writes: {detail}. \
                     Add '{name}' to dependsOn so it runs after, or narrow the scopes \
                     — or omit writes entirely if this worker only reads.",
                    request.name,
                )));
            }
            warnings.push(detail);
        }
        Ok(warnings)
    }

    pub(super) fn install_host_outcome(&mut self, worker: WorkerId, outcome: HostOutcome) -> Result<(), Fault> {
        self.worker_mut(worker)?.host_outcome = Some(outcome);
        Ok(())
    }

    pub(super) fn queued(&self, id: WorkerId) -> bool {
        self.queue.queued(id)
    }

    pub(super) fn observed_capacity(&self) -> (usize, usize) {
        self.queue.observed_capacity()
    }

    pub(super) fn ready(&mut self) -> Result<Vec<WorkerId>, Fault> {
        let ids = self.queue.dispatch()?;
        for id in &ids {
            self.worker_mut(*id)?.status = Status::Running;
        }
        Ok(ids)
    }

    pub(super) fn set_worker_agent(&mut self, id: WorkerId, agent_id: String) -> Result<(), Fault> {
        self.worker_mut(id)?.registration.agent_id = agent_id;
        Ok(())
    }

    pub(super) fn resolved_request(&self, id: WorkerId) -> Result<Resolved, Fault> {
        self.worker(id)
            .map(|worker| worker.registration.resolved())
            .ok_or(Fault::UnknownWorker)
    }

    pub(super) fn open_ids(&self) -> impl Iterator<Item = WorkerId> + '_ {
        self.records
            .iter()
            .filter(|(_, worker)| worker.status != Status::Closed)
            .map(|(id, _)| *id)
    }

    pub(super) fn begin_close(&mut self, id: WorkerId) -> Result<Status, Fault> {
        let worker = self.worker_mut(id)?;
        Ok(*worker.closing.get_or_insert(worker.status))
    }

    pub(super) fn close(&mut self, id: WorkerId) -> Result<Status, Fault> {
        let worker = self.worker(id).ok_or(Fault::UnknownWorker)?;
        let previous = worker.closing.unwrap_or(worker.status);
        self.queue.settle(id, Status::Closed)?;
        let worker = self.worker_mut(id)?;
        worker.status = Status::Closed;
        worker.publish_dependency_evidence();
        Ok(previous)
    }

    pub(super) const fn has_unsettled(&self) -> bool {
        self.queue.has_unsettled()
    }

    pub(super) fn remaining(&self) -> impl Iterator<Item = &str> {
        self.records.values().filter_map(|worker| {
            matches!(worker.status, Status::Pending | Status::Running).then_some(worker.registration.name.as_str())
        })
    }

    pub(super) fn lookup(&self, name: &str) -> Option<WorkerId> {
        self.queue.lookup(name)
    }

    pub(super) fn worker_identity(&self, id: WorkerId) -> Option<(&str, &str, &str)> {
        Some(self.worker(id)?.registration.identity())
    }

    pub(super) fn worker_role(&self, id: WorkerId) -> Option<&str> {
        self.worker(id)?.registration.role()
    }

    pub(super) fn status(&self, id: WorkerId) -> Option<Status> {
        self.worker(id).map(|worker| worker.status)
    }

    pub(super) fn batch_admission_view(&self, id: WorkerId) -> Result<(&str, Status, &[String]), Fault> {
        let worker = self.worker(id).ok_or(Fault::UnknownWorker)?;
        Ok((worker.registration.name(), worker.status, &worker.warnings))
    }

    pub(super) fn worker(&self, id: WorkerId) -> Option<&Worker> {
        self.records.get(&id)
    }

    pub(super) fn retention_overflow(&self, limit: usize) -> usize {
        self.records.len().saturating_sub(limit)
    }

    pub(super) fn idle_retention_candidates(
        &self,
    ) -> impl Iterator<Item = (WorkerId, crate::team::settlement_queue::SettlementId)> + '_ {
        self.records.iter().filter_map(|(&id, worker)| {
            if worker.closing.is_some() || matches!(worker.status, Status::Pending | Status::Running) {
                return None;
            }
            Some((id, worker.result.as_ref()?.receipt))
        })
    }

    pub(super) fn workers(&self) -> impl Iterator<Item = &Worker> {
        self.records.values()
    }

    pub(super) fn remove(&mut self, id: WorkerId) -> Result<(), Fault> {
        self.queue.remove_address(id)?;
        let worker = self.records.remove(&id).ok_or(Fault::UnknownWorker)?;
        self.archive.keep(id, worker);
        Ok(())
    }

    /// Forget a worker that never ran. Nobody can ask for its result.
    pub(super) fn discard(&mut self, id: WorkerId) -> Result<(), Fault> {
        self.queue.remove_address(id)?;
        self.records.remove(&id).map(|_| ()).ok_or(Fault::UnknownWorker)
    }

    fn worker_mut(&mut self, id: WorkerId) -> Result<&mut Worker, Fault> {
        self.records.get_mut(&id).ok_or(Fault::UnknownWorker)
    }
}

fn scopes_overlap(left: &str, right: &str) -> bool {
    let prefix = |path: &str, part: &str| path.strip_prefix(part).is_some_and(|rest| rest.starts_with('/'));
    left == right || prefix(left, right) || prefix(right, left)
}
