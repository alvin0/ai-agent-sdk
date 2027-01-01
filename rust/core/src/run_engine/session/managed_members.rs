//! Public worker records derived from Rust admission, readiness, and settlement.
mod archive;
mod batch;
pub(super) mod dependencies;
mod followup;
mod retained;
mod roster;
mod scopes;
mod settlement;
use super::host_member_outcome::HostOutcome;
use super::{
    managed_queue::{AdmissionKind, AdmissionPlan, Fault, ManagedQueue, Status, WorkerId},
    managed_request::{Context, Resolved},
};
pub(super) use followup::Generation;
pub(super) use retained::MemberView;
use retained::ResultRecord;
pub use retained::{AgentTeamMember, MemberStatus};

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

/// Policy for overlapping declared write scopes.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum ScopePolicy {
    /// Refuse the conflict at admission. This is the default.
    #[default]
    Reject,
    /// Admit with a warning.
    Warn,
    /// Do not check scopes for conflicts.
    Off,
}

/// What a run answers. A run that did not complete is reported in the words of its kind.
#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub(super) enum Trigger {
    /// The task that the worker was started with.
    #[default]
    Task,
    /// An input from a tool of the model.
    Input,
    /// Messages that woke the worker.
    Message,
}

pub(super) struct Worker {
    pub(super) registration: Registration,
    trigger: Trigger,
    input_limit: Option<u32>,
    status: Status,
    closing: Option<Status>,
    host_outcome: Option<HostOutcome>,
    failure_status: Option<super::host_member_outcome::Status>,
    dependencies: dependencies::Commissioned,
    evidence: dependencies::Watchers,
    generation: Generation,
    /// Runs that answered a late message. They belong to the same generation.
    reruns: u32,
    previous: Option<followup::Previous>,
    warnings: Vec<String>,
    result: Option<ResultRecord>,
    error: Option<String>,
    place: Option<u64>,
}

pub(super) struct ManagedMembers {
    queue: ManagedQueue,
    records: BTreeMap<WorkerId, Worker>,
    places: roster::Places,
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
            places: roster::Places::default(),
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
                trigger: Trigger::default(),
                input_limit: None,
                status: Status::Pending,
                closing: None,
                dependencies,
                evidence: dependencies::Watchers::default(),
                generation: Generation::default(),
                reruns: 0,
                previous: None,
                warnings,
                host_outcome: None,
                failure_status: None,
                result: None,
                error: None,
                place: None,
            },
        );
        Ok(id)
    }

    pub(super) fn install_host_outcome(&mut self, worker: WorkerId, outcome: HostOutcome) -> Result<(), Fault> {
        self.worker_mut(worker)?.host_outcome = Some(outcome);
        Ok(())
    }

    pub(super) fn queued(&self, id: WorkerId) -> bool {
        self.queue.queued(id)
    }

    pub(super) fn starts_now(&self, id: WorkerId) -> bool {
        self.queue.starts_now(id)
    }

    pub(super) fn held(&self, id: WorkerId) -> bool {
        self.queue.held(id)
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

    pub(super) fn resolved_request(&self, id: WorkerId) -> Result<Resolved, Fault> {
        self.worker(id)
            .map(|worker| worker.registration.resolved())
            .ok_or(Fault::UnknownWorker)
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

    pub(super) fn remaining(&self, joined: impl Fn(WorkerId) -> bool) -> impl Iterator<Item = &str> {
        self.workers().filter_map(move |(id, worker)| {
            let works = worker.closing.is_none() && matches!(worker.status, Status::Pending | Status::Running);
            let busy = works && joined(id);
            busy.then_some(worker.registration.name.as_str())
        })
    }

    pub(super) fn lookup(&self, name: &str) -> Option<WorkerId> {
        self.queue.lookup(name)
    }

    pub(super) fn worker_identity(&self, id: WorkerId) -> Option<(&str, &str, &str)> {
        Some(self.worker(id)?.registration.identity())
    }

    pub(super) fn specialty(&self, id: WorkerId) -> Option<&str> {
        self.worker(id)?.registration.specialty.as_deref()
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

    pub(super) fn idle_retention_candidates(&self) -> impl Iterator<Item = (WorkerId, SettlementId)> + '_ {
        self.records
            .iter()
            .filter(|(_, worker)| {
                worker.closing.is_none() && !matches!(worker.status, Status::Pending | Status::Running)
            })
            .map(|(&id, worker)| (id, worker.receipt(id)))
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
