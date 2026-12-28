//! End a worker whose setup, task or next input did not arrive.
use super::super::{JsonTeamSessions, timeline::SpawnRejection, wait_model_inputs::Retirement};
use super::{
    Coordinator, Generation, ManagedFault, MemberId, RosterFault, Stamp, Status, TeamRun, WireFault, WorkerTerminal,
    worker_id,
};
use crate::run_engine::{Fault, ModelFailure, Reason};
use crate::team::settlement_queue::Report;
use std::sync::Arc;

fn failed(code: &'static str, message: String) -> WorkerTerminal {
    WorkerTerminal {
        reason: Reason::Error {
            failure: ModelFailure::local(code, message),
        },
        error: None,
        text: String::new(),
        completed: false,
        yielded: false,
        timeout_ms: None,
        structured: None,
    }
}

impl JsonTeamSessions {
    /// End a worker that cannot take part in the team.
    pub(super) fn refuse_worker(
        &mut self,
        member: MemberId,
        message: String,
        at: &Stamp,
    ) -> Result<Vec<MemberId>, ManagedFault> {
        let owner = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        // A worker that waits only for its task has finished its setup.
        let preparing = self.0.setups.pending_count() + usize::from(owner.timeline.preparing(member));
        let (running, limit) = owner.members.observed_capacity();
        owner.timeline.reject_spawn(
            (member, SpawnRejection::Setup),
            (running.saturating_sub(preparing), preparing, limit),
            at,
        );
        self.0
            .settle_failed_setup(member, failed("TEAM_WORKER_SETUP_FAILED", message), at)
    }
}

impl TeamRun {
    /// A host error may also arrive after normal settlement or a replacement.
    pub(in crate::run_engine::session::team_sessions) fn fail_start(
        &mut self,
        member: MemberId,
        message: String,
        stamp: &Stamp,
    ) -> Result<Vec<MemberId>, ManagedFault> {
        let Some(owner) = self.managed.as_ref() else {
            return Ok(Vec::new());
        };
        let started = self
            .sessions
            .get(&member)
            .is_some_and(|s| s.active.is_some() || s.admitting());
        if member == MemberId::LEAD || started || owner.check_start(member).is_err() {
            return Ok(Vec::new());
        }
        self.settle(member, failed("TEAM_WORKER_START_FAILED", message), Some(stamp))
    }

    /// The sender of the host has refused the input that starts this run.
    pub(super) fn reject_input(
        &mut self,
        member: MemberId,
        error: String,
        stamp: &Stamp,
    ) -> Result<Vec<MemberId>, ManagedFault> {
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let generation = owner
            .members
            .generation(worker_id(member)?)
            .ok_or(RosterFault::UnknownWorker)?;
        let report = owner.fail_model_input((member, generation), error, stamp)?;
        self.retire_input_report((member, generation), Retirement::Settled(report), Some(stamp))?;
        self.flush_lead_notices(Some(stamp))?;
        self.managed
            .as_mut()
            .ok_or(WireFault::Run(Fault::InvalidConfig))?
            .ready(Some(stamp))
    }
}

impl Coordinator {
    pub(super) fn fail_model_input(
        &mut self,
        (target, generation): (MemberId, Generation),
        error: String,
        stamp: &Stamp,
    ) -> Result<Option<Arc<Report>>, ManagedFault> {
        let result = self
            .members
            .settle(worker_id(target)?, failed("TEAM_INPUT_DELIVERY_FAILED", error))?;
        self.model_inputs.settle(target, generation);
        self.timeline.worker_settled(target, (Status::Failed, false));
        self.timeline.observe_settlement(target, (Status::Failed, false), stamp);
        Ok(result.map(Arc::new))
    }
}
