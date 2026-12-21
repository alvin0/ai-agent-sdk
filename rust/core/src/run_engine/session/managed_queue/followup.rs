//! Reserve a new execution of an existing roster address.
use super::{AdmissionKind, Fault, ManagedQueue, Status, WorkerId};

pub(in crate::run_engine::session) struct Followup {
    member: WorkerId,
    admission: AdmissionKind,
}

impl ManagedQueue {
    pub(in crate::run_engine::session) fn plan_followup(
        &self,
        member: WorkerId,
        admission: AdmissionKind,
    ) -> Result<Followup, Fault> {
        let worker = self.workers.get(&member).ok_or(Fault::UnknownWorker)?;
        if !matches!(worker.status, Status::Completed | Status::Failed) {
            return Err(Fault::InvalidTransition);
        }
        self.reserve(admission, true)?;
        Ok(Followup { member, admission })
    }

    pub(in crate::run_engine::session) fn commit_followup(&mut self, plan: Followup) -> Result<(), Fault> {
        let Followup { member, admission } = plan;
        let reserved = self.reserve(admission, true)?;
        let worker = self.workers.get_mut(&member).ok_or(Fault::UnknownWorker)?;
        if !matches!(worker.status, Status::Completed | Status::Failed) {
            return Err(Fault::InvalidTransition);
        }
        worker.status = Status::Pending;
        worker.reserved = reserved;
        self.pending += 1;
        self.reserved += usize::from(reserved);
        self.ready_queue(reserved).insert(member);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{AdmissionKind, Fault, ManagedQueue, Status};

    #[test]
    fn an_idle_address_can_rejoin_the_queue_without_duplicate_admission() -> Result<(), Fault> {
        let mut queue = ManagedQueue::new(1, 4)?;
        let reader = queue.admit("reader".into(), &[], AdmissionKind::Direct)?;
        assert_eq!(queue.dispatch()?, [reader]);
        queue.settle(reader, Status::Completed)?;
        let writer = queue.admit("writer".into(), &[], AdmissionKind::Direct)?;
        assert_eq!(queue.dispatch()?, [writer]);
        assert!(matches!(
            queue.plan_followup(reader, AdmissionKind::Direct),
            Err(Fault::Capacity { limit: 1, .. })
        ));
        let followup = queue.plan_followup(reader, AdmissionKind::Queued)?;
        queue.commit_followup(followup)?;
        assert_eq!(queue.lookup("reader"), Some(reader));
        assert!(matches!(
            queue.plan_followup(reader, AdmissionKind::Queued),
            Err(Fault::InvalidTransition)
        ));
        assert!(queue.dispatch()?.is_empty());
        queue.settle(writer, Status::Completed)?;
        assert_eq!(queue.dispatch()?, [reader]);
        Ok(())
    }
}
