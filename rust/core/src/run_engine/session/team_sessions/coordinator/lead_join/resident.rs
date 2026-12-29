//! Local host access to the same lead lease, wake, cancellation and acknowledgment.
use super::{
    Advance, Cause, Coordinator, Fault, JsonTeamSessions, ManagedFault, MemberId, Step, Stop, WakeId, WireFault,
};
use crate::run_engine::session::Stamp;
impl Coordinator {
    pub(super) fn commit_lead(&mut self, stamp: &Stamp, has_input: bool) -> Result<bool, ManagedFault> {
        let active = self
            .lead_join
            .active
            .as_ref()
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;

        if active.run && active.returned && self.automatic_lead {
            self.lead_boundary(true, stamp);
        }
        self.release_lead_end(stamp);
        self.lead_join.active = None;
        self.finish_progress(stamp, Stop::RunEnded);
        let wake_lead = std::mem::take(&mut self.lead_wake_pending) && has_input;
        Ok(wake_lead)
    }
}

impl JsonTeamSessions {
    pub(in crate::run_engine::session::team_sessions) fn reserve_lead(&mut self) -> Result<(), ManagedFault> {
        self.reserve_join((false, true)).map(drop)
    }

    pub(in crate::run_engine::session::team_sessions) fn lead_step(
        &mut self,
        wake: Option<WakeId>,
        stamp: &Stamp,
    ) -> Result<Step, ManagedFault> {
        let owner = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        owner.open_round()?;
        let id = owner
            .lead_join
            .active
            .as_ref()
            .ok_or(WireFault::Run(Fault::CompletionOrder))?
            .id;
        let lead = self
            .0
            .sessions
            .get_mut(&MemberId::LEAD)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let step = owner.next_lead_join(lead, &Advance::resident(id, wake, stamp.clone()))?;
        if matches!(step, Step::Finished | Step::Exhausted { .. } | Step::Closed) {
            owner.commit_lead(stamp, owner.owes_answer(lead))?;
        }
        Ok(step)
    }

    pub(in crate::run_engine::session::team_sessions) fn cancel_lead(
        &mut self,
        stamp: &Stamp,
        aborted: bool,
    ) -> Result<Vec<MemberId>, ManagedFault> {
        let cause = if aborted { Cause::Abort } else { Cause::Failure };
        self.0.reserve_join_cancel(stamp, cause)
    }

    pub(in crate::run_engine::session::team_sessions) fn cancelled_lead(
        &mut self,
        stamp: &Stamp,
    ) -> Result<Vec<MemberId>, ManagedFault> {
        let (ready, removed) = self.finish_cancellations(stamp)?;
        self.forget_members(&removed);
        self.0.removed.extend(removed);
        Ok(ready)
    }
}
