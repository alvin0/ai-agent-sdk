//! Local host access to the same lead lease, wake, cancellation and acknowledgment.
use super::{
    Advance, Cause, Coordinator, Fault, JsonTeamSessions, ManagedFault, MemberId, Step, Stop, WakeId, WireFault,
};
use crate::run_engine::session::Stamp;
impl Coordinator {
    pub(super) fn steered(&mut self, running: bool, stamp: &Stamp) -> bool {
        // A running lead reads the injected message before deciding whether to wake.
        if !running {
            self.lead_run.owed = true;
            self.timeline.wake(super::WakeReason::Steering, stamp);
        }
        !running
    }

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
    pub(in crate::run_engine::session::team_sessions) fn steer_input(
        &mut self,
        text: String,
        stamp: &Stamp,
        interruption: Option<&crate::run_engine::agent::Cancel>,
    ) -> Result<(bool, bool), ManagedFault> {
        use crate::team::coordination::{self, Steer};
        let owner = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let lead = self
            .0
            .sessions
            .get_mut(&MemberId::LEAD)
            .ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let mut wake = false;
        let accepted = coordination::steer(text, |effect| -> Result<(), ManagedFault> {
            match (effect, interruption) {
                (Steer::StopProgress, _) => owner.finish_progress(stamp, Stop::Steered),
                (Steer::Inject(text), _) => {
                    let id = owner.identity.allocate()?;
                    let input = crate::run_engine::agent::UserMessage::new().text(text).into_message(id);
                    lead.inject_message(input)?;
                }
                (Steer::Interrupt, Some(signal)) => {
                    signal.cancel("steered");
                }
                (Steer::Interrupt, None) => {}
                (Steer::Wake, _) => wake = owner.steered(lead.active.is_some(), stamp),
            }
            Ok(())
        })?;
        Ok((accepted, wake))
    }

    pub(in crate::run_engine::session::team_sessions) fn quiet_step(
        &mut self,
        stamp: &Stamp,
    ) -> Result<Step, ManagedFault> {
        let owner = self.0.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if owner.lead_join.active.is_none() {
            self.reserve_join((false, false))?;
        }
        self.lead_step(None, stamp, false)
    }

    pub(in crate::run_engine::session::team_sessions) fn reserve_lead(&mut self) -> Result<(), ManagedFault> {
        self.reserve_join((false, true)).map(drop)
    }

    pub(in crate::run_engine::session::team_sessions) fn lead_step(
        &mut self,
        wake: Option<WakeId>,
        stamp: &Stamp,
        stopped: bool,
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
        let mut input = Advance::resident(id, wake, stamp.clone());
        input.stopped = stopped;
        let step = owner.next_lead_join(lead, &input)?;
        let failed_quiet = matches!(step, Step::Failed { .. }) && !owner.lead_join.runs();
        if failed_quiet || matches!(step, Step::Finished | Step::Exhausted { .. } | Step::Closed) {
            owner.commit_lead(stamp, owner.owes_answer(lead))?;
        }
        Ok(step)
    }

    pub(in crate::run_engine::session::team_sessions) fn owns_group(&self) -> bool {
        self.0.managed.as_ref().is_some_and(|owner| owner.lead_join.runs())
    }

    pub(in crate::run_engine::session::team_sessions) fn cancel_lead(
        &mut self,
        stamp: &Stamp,
        cause: Cause,
    ) -> Result<Vec<MemberId>, ManagedFault> {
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
