use super::{Fault, ManagedFault, MemberId, TeamRun, WireFault, member_id};

impl TeamRun {
    pub(super) fn reject_delivery(
        &mut self,
        member: MemberId,
        stamp: &super::Stamp,
        error: ManagedFault,
    ) -> Result<String, ManagedFault> {
        use crate::run_engine::{session::managed_queue::Status, wire::encode};
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let worker = super::worker_id(member)?;
        let (busy, limit) = owner.observation_capacity();
        owner.timeline.start_spawn(member, Some(stamp), true);
        let preparing = owner.timeline.preparing_workers();
        owner.timeline.reject_spawn(
            (member, super::super::timeline::SpawnRejection::Setup),
            (busy.saturating_sub(preparing), preparing, limit),
            stamp,
        );
        owner.timeline.worker_settled(member, (Status::Failed, false));
        owner.members.close(worker)?;
        self.sessions.remove(&member);
        self.detach_worker(member)?;
        let timeline = self
            .managed
            .as_mut()
            .ok_or(WireFault::Run(Fault::InvalidConfig))?
            .take_timeline()?;
        let ManagedFault::Argument { code, message } = error else {
            return Err(error);
        };
        Ok(encode(&serde_json::json!({
            "fault": {"code": code, "message": message, "argument": true},
            "timeline": timeline,
        }))?)
    }

    pub(in crate::run_engine::session::team_sessions) fn retire_overflow(&mut self) -> Result<(), ManagedFault> {
        let owner = self.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let overflow = owner.members.retention_overflow(owner.max_retained_workers);
        if overflow == 0 {
            return Ok(());
        }
        let candidates = owner
            .members
            .idle_retention_candidates()
            .filter(|(_, receipt)| owner.lead_received.contains(*receipt))
            .filter_map(|(id, _)| match member_id(id) {
                Ok(member) if self.retention_reserved(member) => None,
                result => Some(result),
            })
            .take(overflow)
            .collect::<Result<Vec<_>, _>>()?;
        for member in candidates {
            self.detach_worker(member)?;
            self.forget_cancelled(member);
            self.removed.push(member);
        }
        Ok(())
    }

    fn retention_reserved(&self, member: MemberId) -> bool {
        self.sessions
            .get(&member)
            .is_some_and(|session| session.active.is_some() || session.compaction.is_some())
            || self.waits.targets_member(member)
            || self
                .direct_controls
                .values()
                .any(|(_, request)| request.targets.contains(&member))
            || self
                .pending_wakes
                .iter()
                .any(|(_, request, _)| request.targets.contains(&member))
    }
}
