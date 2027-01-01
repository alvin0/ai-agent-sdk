//! The order of the members. A worker takes its place when its setup has ended, so a fast setup
//! overtakes a slow one.
use super::{Fault, ManagedMembers, Status, Worker, WorkerId};

#[derive(Default)]
pub(super) struct Places {
    next: u64,
    last: Option<WorkerId>,
    /// The places differ from the order of the requests.
    overtaken: bool,
}

impl Places {
    fn take(&mut self, worker: WorkerId) -> u64 {
        self.overtaken |= self.last.is_some_and(|last| last > worker);
        self.last = Some(worker);
        self.next = self.next.saturating_add(1);
        self.next
    }
}

impl ManagedMembers {
    pub(in crate::run_engine::session) fn draining(&self, id: WorkerId) -> bool {
        self.queue.draining(id)
    }

    pub(in crate::run_engine::session) fn drain(&mut self, id: WorkerId) -> Result<bool, Fault> {
        // A host scheduler can still be handling the cancel request. Until
        // begin_close arrives it owns any follow-up it already accepted.
        if !self.queue.drain(id)? {
            return Ok(false);
        }
        // A bounded close settles the task. Only conflicting writes must
        // wait for the actual effect to return and release its scopes.
        self.queue.release(id);
        self.hold_dependents(id, true);
        Ok(true)
    }

    /// The worker is set up and joins the team.
    pub(in crate::run_engine::session) fn join(
        &mut self,
        id: WorkerId,
        agent_id: String,
        conversation: Option<String>,
    ) -> Result<(), Fault> {
        let place = self.places.take(id);
        let worker = self.worker_mut(id)?;
        worker.registration.agent_id = agent_id;
        if let Some(id) = conversation {
            worker.registration.conversation_id = id;
        }
        worker.place = Some(place);
        Ok(())
    }

    /// The workers in the order of the roster. The ones without a place yet are the last.
    pub(in crate::run_engine::session) fn workers(&self) -> impl Iterator<Item = (WorkerId, &Worker)> {
        let mut workers = self
            .records
            .iter()
            .map(|(&id, worker)| (id, worker))
            .collect::<Vec<_>>();
        if self.places.overtaken {
            workers.sort_by_key(|(_, worker)| worker.place.unwrap_or(u64::MAX));
        }
        workers.into_iter()
    }

    pub(in crate::run_engine::session) fn open_ids(&self) -> impl Iterator<Item = WorkerId> + '_ {
        self.workers()
            .filter(|(_, worker)| worker.status != Status::Closed)
            .map(|(id, _)| id)
    }
}
