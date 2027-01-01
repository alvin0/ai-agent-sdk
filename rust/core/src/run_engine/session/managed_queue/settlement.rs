//! Settle, redirect, and retire reserved worker addresses.
use super::{BTreeMap, BTreeSet, Fault, ManagedQueue, Status, WorkerId};

impl ManagedQueue {
    /// A close reached its deadline. The address and write claims stay in
    /// force until the original run returns, but another task can start now.
    pub(in crate::run_engine::session) fn drain(&mut self, id: WorkerId) -> Result<bool, Fault> {
        let worker = self.workers.get_mut(&id).ok_or(Fault::UnknownWorker)?;
        if worker.status != Status::Running || worker.draining {
            return Ok(false);
        }
        self.running = self.running.checked_sub(1).ok_or(Fault::InvalidTransition)?;
        worker.draining = true;
        Ok(true)
    }

    pub(in crate::run_engine::session) fn draining(&self, id: WorkerId) -> bool {
        self.workers.get(&id).is_some_and(|worker| worker.draining)
    }

    pub(in crate::run_engine::session) fn settle(&mut self, id: WorkerId, status: Status) -> Result<(), Fault> {
        if !status.terminal() {
            return Err(Fault::InvalidTransition);
        }
        let worker = self.workers.get_mut(&id).ok_or(Fault::UnknownWorker)?;
        match worker.status {
            Status::Running if worker.draining => worker.draining = false,
            Status::Running => self.running = self.running.checked_sub(1).ok_or(Fault::InvalidTransition)?,
            Status::Pending if matches!(status, Status::Closed | Status::Failed) => {
                self.ready_reserved.remove(&id);
                self.ready_queued.remove(&id);
                if worker.reserved {
                    self.reserved = self.reserved.checked_sub(1).ok_or(Fault::InvalidTransition)?;
                }
                self.pending = self.pending.checked_sub(1).ok_or(Fault::InvalidTransition)?;
                unlink_dependencies(&mut self.dependents, id, std::mem::take(&mut worker.depends_on));
            }
            Status::Completed | Status::Failed | Status::Closed if status == Status::Closed => (),
            Status::Pending | Status::Completed | Status::Failed | Status::Closed => {
                return Err(Fault::InvalidTransition);
            }
        }
        worker.status = status;
        self.release(id);
        Ok(())
    }

    /// The workers that wait for this one go on, unless they also wait for others.
    pub(in crate::run_engine::session) fn release(&mut self, id: WorkerId) {
        for dependent in self.dependents.remove(&id).into_iter().flatten() {
            let ready = self.workers.get_mut(&dependent).and_then(|worker| {
                (worker.depends_on.remove(&id) && worker.depends_on.is_empty() && worker.status == Status::Pending)
                    .then_some(worker.reserved)
            });
            if let Some(reserved) = ready {
                self.ready_queue(reserved).insert(dependent);
            }
        }
    }

    /// A worker that has not started waits for this producer again.
    pub(in crate::run_engine::session) fn hold(&mut self, waiting: WorkerId, producer: WorkerId) {
        let Some(worker) = self.workers.get_mut(&waiting) else {
            return;
        };
        worker.depends_on.insert(producer);
        self.ready_reserved.remove(&waiting);
        self.ready_queued.remove(&waiting);
        self.dependents.entry(producer).or_default().insert(waiting);
    }

    /// Retire one activation and preserve the address and its dependents for its replacement.
    pub(in crate::run_engine::session) fn redirect(&mut self, id: WorkerId) -> Result<(), Fault> {
        let worker = self.workers.get_mut(&id).ok_or(Fault::UnknownWorker)?;
        match worker.status {
            Status::Running => {
                self.running = self.running.checked_sub(1).ok_or(Fault::InvalidTransition)?;
                self.pending += 1;
                worker.status = Status::Pending;
            }
            Status::Pending => {
                let dependencies = std::mem::take(&mut worker.depends_on);
                unlink_dependencies(&mut self.dependents, id, dependencies);
            }
            Status::Completed | Status::Failed | Status::Closed => return Err(Fault::InvalidTransition),
        }
        let reserved = worker.reserved;
        self.ready_queue(reserved).insert(id);
        Ok(())
    }

    pub(in crate::run_engine::session) fn remove_address(&mut self, id: WorkerId) -> Result<(), Fault> {
        let worker = self.workers.get(&id).ok_or(Fault::UnknownWorker)?;
        if !worker.status.terminal() {
            return Err(Fault::InvalidTransition);
        }
        if self.addresses.get(&worker.name) == Some(&id) {
            self.addresses.remove(&worker.name);
        }
        self.workers.remove(&id);
        Ok(())
    }
}

fn unlink_dependencies(
    dependents: &mut BTreeMap<WorkerId, BTreeSet<WorkerId>>,
    worker: WorkerId,
    dependencies: BTreeSet<WorkerId>,
) {
    for dependency in dependencies {
        if let Some(waiting) = dependents.get_mut(&dependency) {
            waiting.remove(&worker);
        }
    }
}
