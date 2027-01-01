//! Keep accepted worker admissions and dependency readiness in the team handle.
mod followup;
mod settlement;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub(super) struct WorkerId(u32);

impl WorkerId {
    pub(super) const fn from_slot(slot: u32) -> Self {
        Self(slot)
    }

    pub(super) const fn value(self) -> u32 {
        self.0
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Fault {
    InvalidLimit,
    Duplicate(String),
    UnknownDependency(String),
    UnknownWorker,
    WriteScopeConflict(String),
    Capacity {
        limit: usize,
        queue_ahead: bool,
    },
    BatchCapacity {
        free: usize,
        queued: usize,
        active_limit: usize,
        queue_limit: usize,
        requested: usize,
    },
    BatchDuplicate(String),
    InvalidTransition,
    IdExhausted,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub(super) enum AdmissionKind {
    #[default]
    Direct,
    Queued,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Status {
    Pending,
    Running,
    Completed,
    Failed,
    Closed,
}

impl Status {
    const fn terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Closed)
    }
}

pub(super) struct AdmissionPlan {
    name: String,
    dependencies: BTreeSet<WorkerId>,
    reserved: bool,
}

struct Worker {
    name: String,
    status: Status,
    draining: bool,
    reserved: bool,
    depends_on: BTreeSet<WorkerId>,
}

pub(super) struct ManagedQueue {
    workers: BTreeMap<WorkerId, Worker>,
    addresses: BTreeMap<String, WorkerId>,
    dependents: BTreeMap<WorkerId, BTreeSet<WorkerId>>,
    ready_reserved: BTreeSet<WorkerId>,
    ready_queued: BTreeSet<WorkerId>,
    reserved: usize,
    pending: usize,
    running: usize,
    active_limit: usize,
    queue_limit: usize,
    next_worker: u32,
}

impl ManagedQueue {
    pub(super) fn queued(&self, id: WorkerId) -> bool {
        self.workers
            .get(&id)
            .is_some_and(|worker| worker.status == Status::Pending && !worker.reserved)
    }

    /// Whether nothing but its setup keeps the worker from its first run.
    pub(super) fn starts_now(&self, id: WorkerId) -> bool {
        !self.queued(id) || self.ready_queued.iter().take(self.free()).any(|&next| next == id)
    }

    /// Whether the worker waits for the result of another one.
    pub(super) fn held(&self, id: WorkerId) -> bool {
        self.workers
            .get(&id)
            .is_some_and(|worker| !worker.depends_on.is_empty())
    }

    /// The workers that have a slot. One that waits for another worker has it already.
    pub(super) fn observed_capacity(&self) -> (usize, usize) {
        (self.running + self.reserved, self.active_limit)
    }

    pub(super) fn new(active_limit: usize, queue_limit: usize) -> Result<Self, Fault> {
        if active_limit == 0 {
            return Err(Fault::InvalidLimit);
        }
        Ok(Self {
            workers: BTreeMap::new(),
            addresses: BTreeMap::new(),
            dependents: BTreeMap::new(),
            ready_reserved: BTreeSet::new(),
            ready_queued: BTreeSet::new(),
            reserved: 0,
            pending: 0,
            running: 0,
            active_limit,
            queue_limit,
            next_worker: 0,
        })
    }

    pub(super) const fn has_unsettled(&self) -> bool {
        self.pending != 0 || self.running != 0
    }

    pub(super) fn lookup(&self, name: &str) -> Option<WorkerId> {
        self.addresses.get(name).copied()
    }

    #[cfg(test)]
    pub(super) fn admit(
        &mut self,
        name: String,
        depends_on: &[String],
        kind: AdmissionKind,
    ) -> Result<WorkerId, Fault> {
        let plan = self.plan(name, depends_on, kind)?;
        self.commit(plan)
    }

    pub(super) fn plan(
        &self,
        name: String,
        depends_on: &[String],
        kind: AdmissionKind,
    ) -> Result<AdmissionPlan, Fault> {
        if self.addresses.contains_key(&name) {
            return Err(Fault::Duplicate(name));
        }
        let dependencies = self.dependencies(depends_on)?;
        let reserved = self.reserve(kind, dependencies.is_empty())?;
        Ok(AdmissionPlan {
            name,
            dependencies,
            reserved,
        })
    }

    /// Whether this many workers fit into the free slots and the queue.
    pub(super) fn check_batch(&self, requested: usize) -> Result<(), Fault> {
        let queued = self.pending - self.reserved;
        let free = self.free();
        if requested.saturating_add(queued) > free.saturating_add(self.queue_limit) {
            return Err(Fault::BatchCapacity {
                free,
                queued,
                active_limit: self.active_limit,
                queue_limit: self.queue_limit,
                requested,
            });
        }
        Ok(())
    }

    pub(super) fn plan_ready_batch(&self, names: &[&str]) -> Result<Vec<AdmissionPlan>, Fault> {
        self.check_batch(names.len())?;
        let count = u32::try_from(names.len()).map_err(|_| Fault::IdExhausted)?;
        self.next_worker.checked_add(count).ok_or(Fault::IdExhausted)?;
        let mut seen = BTreeSet::new();
        names
            .iter()
            .map(|&name| {
                if self.addresses.contains_key(name) {
                    return Err(Fault::Duplicate(name.into()));
                }
                if !seen.insert(name) {
                    return Err(Fault::BatchDuplicate(name.into()));
                }
                Ok(AdmissionPlan {
                    name: name.into(),
                    dependencies: BTreeSet::new(),
                    reserved: false,
                })
            })
            .collect()
    }

    pub(super) fn ancestors(&self, plan: &AdmissionPlan) -> BTreeSet<WorkerId> {
        let mut seen = BTreeSet::new();
        let mut visiting = plan.dependencies.iter().copied().collect::<Vec<_>>();
        while let Some(id) = visiting.pop() {
            if seen.insert(id)
                && let Some(worker) = self.workers.get(&id)
            {
                visiting.extend(worker.depends_on.iter().copied());
            }
        }
        seen
    }

    pub(super) fn commit(&mut self, plan: AdmissionPlan) -> Result<WorkerId, Fault> {
        let AdmissionPlan {
            name,
            dependencies,
            reserved,
        } = plan;
        let id = WorkerId(self.next_worker);
        self.next_worker = self.next_worker.checked_add(1).ok_or(Fault::IdExhausted)?;
        for dependency in &dependencies {
            self.dependents.entry(*dependency).or_default().insert(id);
        }
        if dependencies.is_empty() {
            self.ready_queue(reserved).insert(id);
        }
        if reserved {
            self.reserved += 1;
        }
        self.addresses.insert(name.clone(), id);
        self.workers.insert(
            id,
            Worker {
                name,
                status: Status::Pending,
                draining: false,
                reserved,
                depends_on: dependencies,
            },
        );
        self.pending += 1;
        Ok(id)
    }

    fn reserve(&self, admission: AdmissionKind, runnable: bool) -> Result<bool, Fault> {
        let free = self.free();
        let queue_ahead = !self.ready_queued.is_empty();
        if admission == AdmissionKind::Direct {
            return if free <= self.ready_queued.len() {
                Err(Fault::Capacity {
                    limit: self.active_limit,
                    queue_ahead,
                })
            } else {
                Ok(true)
            };
        }
        let can_start = runnable && self.ready_queued.len() < free;
        let queued = self.pending - self.reserved;
        if !can_start && queued.saturating_sub(self.ready_queued.len().min(free)) >= self.queue_limit {
            return Err(Fault::Capacity {
                limit: self.queue_limit,
                queue_ahead,
            });
        }
        Ok(false)
    }

    fn free(&self) -> usize {
        self.active_limit.saturating_sub(self.running + self.reserved)
    }

    fn ready_queue(&mut self, reserved: bool) -> &mut BTreeSet<WorkerId> {
        if reserved {
            &mut self.ready_reserved
        } else {
            &mut self.ready_queued
        }
    }

    fn dependencies(&self, names: &[String]) -> Result<BTreeSet<WorkerId>, Fault> {
        let mut ids = BTreeSet::new();
        for name in names {
            let id = self
                .addresses
                .get(name)
                .copied()
                .ok_or_else(|| Fault::UnknownDependency(name.clone()))?;
            let worker = self
                .workers
                .get(&id)
                .ok_or_else(|| Fault::UnknownDependency(name.clone()))?;
            if !worker.status.terminal() {
                ids.insert(id);
            }
        }
        Ok(ids)
    }

    pub(super) fn dispatch(&mut self) -> Result<Vec<WorkerId>, Fault> {
        let mut ready = Vec::new();
        while let Some((id, reserved)) = self.next_ready() {
            self.ready_queue(reserved).remove(&id);
            let worker = self.workers.get_mut(&id).ok_or(Fault::UnknownWorker)?;
            if worker.status != Status::Pending || !worker.depends_on.is_empty() {
                return Err(Fault::InvalidTransition);
            }
            self.pending = self.pending.checked_sub(1).ok_or(Fault::InvalidTransition)?;
            if reserved {
                self.reserved = self.reserved.checked_sub(1).ok_or(Fault::InvalidTransition)?;
            }
            worker.reserved = false;
            worker.status = Status::Running;
            self.running += 1;
            ready.push(id);
        }
        Ok(ready)
    }

    fn next_ready(&self) -> Option<(WorkerId, bool)> {
        let reserved = self.ready_reserved.first().map(|id| (*id, true));
        let queued = if self.free() == 0 {
            None
        } else {
            self.ready_queued.first().map(|id| (*id, false))
        };
        reserved.into_iter().chain(queued).min()
    }
}

#[cfg(test)]
mod tests;
