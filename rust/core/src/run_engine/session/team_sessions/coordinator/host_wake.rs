//! The application wakes a member that has input but no run.
use super::super::{JsonTeamSessions, TeamRun, timeline::WakeReason};
use super::{ManagedFault, MemberId, RosterFault, followups::Activation, model_input::completed, worker_id};
use crate::run_engine::{
    Fault,
    session::{Stamp, managed_queue::Status},
    wire::{WireFault, encode},
};
use serde::Serialize;

/// The runs that the wake starts. The host starts the run of the lead itself.
#[derive(Serialize)]
struct Woken {
    #[serde(skip_serializing_if = "Option::is_none")]
    timeline: Option<Box<serde_json::value::RawValue>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    activations: Vec<Activation>,
    #[serde(rename = "wakeTimers", skip_serializing_if = "Vec::is_empty")]
    wake_timers: Vec<super::wake_deadlines::WakeTimer>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    ready: Vec<MemberId>,
}

impl JsonTeamSessions {
    pub(in crate::run_engine::session::team_sessions) fn note_lead_wake(
        &mut self,
        reason: WakeReason,
        stamp: &Stamp,
    ) -> Result<(), ManagedFault> {
        let owner = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        // An empty wake is observable but cannot make a later host spawn lead-driven.
        let lead = self
            .0
            .sessions
            .get(&MemberId::LEAD)
            .ok_or(WireFault::Run(Fault::InvalidConfig))?;
        owner.lead_run.owed = lead.has_unanswered_input();
        owner.timeline.wake(reason, stamp);
        Ok(())
    }

    pub(super) fn host_wake(
        &mut self,
        member: Option<MemberId>,
        reason: WakeReason,
        stamp: &Stamp,
    ) -> Result<String, ManagedFault> {
        let ready = if let Some(worker) = member {
            self.0.wake_worker(worker, reason, stamp)?
        } else {
            self.note_lead_wake(reason, stamp)?;
            Vec::new()
        };
        let owner = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        Ok(encode(&Woken {
            timeline: owner.take_timeline()?,
            wake_timers: owner.take_timers(),
            activations: std::mem::take(&mut self.0.activations),
            ready,
        })?)
    }
}

impl TeamRun {
    /// A busy worker runs again if it does not read its input. An idle one starts now.
    pub(in crate::run_engine::session::team_sessions) fn wake_worker(
        &mut self,
        member: MemberId,
        reason: WakeReason,
        stamp: &Stamp,
    ) -> Result<Vec<MemberId>, ManagedFault> {
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let worker = worker_id(member)?;
        let status = owner.members.status(worker).ok_or(RosterFault::UnknownWorker)?;
        if status == Status::Closed || owner.members.is_closing(worker) {
            return Err(RosterFault::UnknownWorker.into());
        }
        if completed(status) {
            owner.admit_input(member)?;
        }
        owner.check_wake(member)?;
        owner.timeline.woken(member, reason);
        if !completed(status) {
            owner.late_mail(member, stamp)?;
            return Ok(Vec::new());
        }
        let waits = self
            .sessions
            .get(&member)
            .is_some_and(|session| session.has_unanswered_input());
        // Without an input the worker does nothing. It keeps the slot that this wake has taken.
        if waits {
            owner.rest_nothing(member, stamp)?;
        }
        self.activate_model_inputs(Some(stamp))
    }
}
