use super::super::wait_model_inputs::Retirement;
use super::{Fault, ManagedFault, MemberId, TeamRun, WireFault, member_id};

impl TeamRun {
    /// A worker whose setup failed never joined the team. Its name is free for
    /// the next attempt.
    pub(super) fn discard_failed_setup(&mut self, member: MemberId, stamp: &super::Stamp) -> Result<(), ManagedFault> {
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        owner.push_batches.setup_failed(member);
        // Nothing can run the input that the worker got before. A call that waits
        // for its result must not wait any more.
        for generation in owner.model_inputs.cancel_queued(member) {
            self.retire_input_report((member, generation), Retirement::Removed, Some(stamp))?;
        }
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        owner.members.discard(super::worker_id(member)?)?;
        self.release_address(member)?;
        self.forget_cancelled(member);
        self.removed.push(member);
        Ok(())
    }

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
        owner.timeline.start_spawn(member, Some(stamp));
        owner.announce((member, worker))?;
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
        let (code, message, argument) = match error {
            ManagedFault::Argument { code, message } => (code, message, true),
            ManagedFault::Roster { code, message } => (code, message, false),
            other => return Err(other),
        };
        Ok(encode(&serde_json::json!({
            "fault": {"code": code, "message": message, "argument": argument},
            "timeline": timeline,
        }))?)
    }

    pub(in crate::run_engine::session::team_sessions) fn retire_overflow(
        &mut self,
        stamp: &super::Stamp,
    ) -> Result<(), ManagedFault> {
        let owner = self.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let overflow = owner.members.retention_overflow(owner.limits.retained_workers);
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
        if !candidates.is_empty()
            && let Some(owner) = &mut self.managed
        {
            owner.timeline.publish_acceptances();
        }
        for member in candidates {
            self.detach_address(member, stamp)?;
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
            || self
                .managed
                .as_ref()
                .is_some_and(|owner| owner.model_inputs.queued(member))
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
