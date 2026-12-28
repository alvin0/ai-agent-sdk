//! Start a new run of an existing roster address.
use super::{Fault, ManagedQueue, Status, WorkerId};

impl ManagedQueue {
    /// An idle worker takes an input only when it can start at once.
    pub(in crate::run_engine::session) fn check_followup(&self, member: WorkerId) -> Result<(), Fault> {
        self.idle(member)?;
        if self.free() > self.ready_queued.len() {
            return Ok(());
        }
        Err(Fault::Capacity {
            limit: self.active_limit,
            queue_ahead: false,
        })
    }

    pub(in crate::run_engine::session) fn has_slot(&self) -> bool {
        self.free() > 0
    }

    /// A worker with an accepted input keeps its slot. Workers in the queue start after it.
    pub(in crate::run_engine::session) fn commit_followup(&mut self, member: WorkerId) -> Result<(), Fault> {
        self.idle(member)?;
        if !self.has_slot() {
            return Err(Fault::InvalidTransition);
        }
        let worker = self.workers.get_mut(&member).ok_or(Fault::UnknownWorker)?;
        worker.status = Status::Pending;
        worker.reserved = true;
        self.pending += 1;
        self.reserved += 1;
        self.ready_queue(true).insert(member);
        Ok(())
    }

    fn idle(&self, member: WorkerId) -> Result<(), Fault> {
        let worker = self.workers.get(&member).ok_or(Fault::UnknownWorker)?;
        if matches!(worker.status, Status::Completed | Status::Failed) {
            Ok(())
        } else {
            Err(Fault::InvalidTransition)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Fault, ManagedQueue, Status};
    use crate::run_engine::session::managed_queue::AdmissionKind;

    #[test]
    fn an_idle_address_starts_again_before_the_queue_and_never_twice() -> Result<(), Fault> {
        let mut queue = ManagedQueue::new(1, 4)?;
        let reader = queue.admit("reader".into(), &[], AdmissionKind::Direct)?;
        assert_eq!(queue.dispatch()?, [reader]);
        assert_eq!(queue.check_followup(reader), Err(Fault::InvalidTransition));
        let writer = queue.admit("writer".into(), &[], AdmissionKind::Queued)?;
        assert!(queue.dispatch()?.is_empty());
        queue.settle(reader, Status::Completed)?;
        queue.commit_followup(reader)?;
        assert_eq!(queue.commit_followup(reader), Err(Fault::InvalidTransition));
        assert_eq!(queue.dispatch()?, [reader]);
        assert!(queue.dispatch()?.is_empty());
        queue.settle(reader, Status::Completed)?;
        assert_eq!(queue.dispatch()?, [writer]);
        let full = Fault::Capacity {
            limit: 1,
            queue_ahead: false,
        };
        assert_eq!(queue.check_followup(reader), Err(full));
        assert_eq!(queue.lookup("reader"), Some(reader));
        Ok(())
    }

    #[test]
    fn a_dependent_waits_for_the_next_run_of_its_producer() -> Result<(), Fault> {
        let mut queue = ManagedQueue::new(3, 4)?;
        let producer = queue.admit("producer".into(), &[], AdmissionKind::Direct)?;
        let consumer = queue.admit("consumer".into(), &["producer".into()], AdmissionKind::Direct)?;
        assert_eq!(queue.dispatch()?, [producer]);
        queue.settle(producer, Status::Completed)?;
        queue.commit_followup(producer)?;
        queue.hold(consumer, producer);
        assert_eq!(queue.dispatch()?, [producer]);
        queue.settle(producer, Status::Completed)?;
        assert_eq!(queue.dispatch()?, [consumer]);
        Ok(())
    }
}
