//! The lead waits at the door of its next step while the host sends a report to it.
use super::super::local_loop::Waiting;
use super::{Coordinator, Fault, JsonSession, ManagedFault, Stamp, TeamRun, WireFault, caller_mail::Ticket};
use crate::run_engine::{EffectId, Step};

pub(super) struct Door {
    ticket: Ticket,
    /// The place where the run of the lead is parked.
    effect: Option<EffectId>,
    answered: Option<Stamp>,
}

impl Door {
    pub(super) const fn new(ticket: Ticket) -> Self {
        Self {
            ticket,
            effect: None,
            answered: None,
        }
    }
}

impl Coordinator {
    fn door(&mut self) -> Option<&mut Door> {
        self.caller_mail.as_mut()?.door.as_mut()
    }

    pub(in crate::run_engine::session::team_sessions) fn holds_lead(&self) -> bool {
        self.caller_mail.as_ref().is_some_and(|mail| mail.door.is_some())
    }

    pub(super) fn answer_door(&mut self, ticket: Ticket, stamp: &Stamp) {
        if let Some(door) = self.door().filter(|door| door.ticket == ticket) {
            door.answered = Some(stamp.clone());
        }
    }

    pub(super) fn forget_door(&mut self) {
        if let Some(mail) = &mut self.caller_mail {
            mail.door = None;
        }
    }

    /// The host has answered, so the lead can go on.
    pub(super) fn opened_door(&mut self) -> Option<Stamp> {
        self.door()?.answered.clone()
    }

    pub(super) fn waits_at_door(&mut self, effect: EffectId) -> bool {
        self.door().is_some_and(|door| door.effect == Some(effect))
    }
}

impl TeamRun {
    /// Park a lead that stopped for a report, or for its team at the end of its turn.
    pub(in crate::run_engine::session::team_sessions) fn hold_lead(
        &mut self,
        session: &mut JsonSession,
        stamp: &Stamp,
    ) -> Result<Option<Waiting>, ManagedFault> {
        let door = self.managed.as_mut().and_then(Coordinator::door);
        let active = session.active.as_mut().filter(|active| active.run.takes_team_input());
        let (Some(door), Some(active)) = (door, active) else {
            return self.enter_meeting(session, stamp);
        };
        let effect = active.run.next_id().map_err(WireFault::Run)?;
        door.effect = Some(effect);
        Ok(Some(Waiting::listen(effect, None)))
    }

    /// The report is in the history of the lead now, unless the host kept it.
    pub(super) fn leave_door(&mut self, lead: &mut JsonSession) -> Result<Step, ManagedFault> {
        if let Some(owner) = &mut self.managed {
            owner.forget_door();
        }
        let active = lead.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
        Ok(active.run.leave_door(Step::default()).map_err(WireFault::Run)?)
    }
}
