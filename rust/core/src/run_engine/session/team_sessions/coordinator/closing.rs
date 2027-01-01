//! Team close reserves all cancellations before any host operation can settle.
use super::super::controls::{self, LocalResult};
use super::super::{wait_model_inputs::Retirement, worker_setup::continuations::Attempt};
use super::{
    Close, Fault, JsonSession, ManagedFault, MemberId, Stamp, Status, TeamRun, WireFault, member_id, worker_id,
};
use crate::run_engine::{EffectId, ToolOutcome};
use serde_json::json;
use std::sync::Arc;

impl super::Coordinator {
    /// Another worker still works, and its end tells the lead about both.
    fn others_rouse(&self, member: MemberId) -> bool {
        self.members
            .open_ids()
            .filter_map(|id| member_id(id).ok())
            .any(|other| other != member && self.rouses(other) && self.pending(other))
    }
}

impl TeamRun {
    pub(in crate::run_engine::session::team_sessions) fn forget_cancelled(&mut self, member: MemberId) {
        self.observations.remove(&member);
        self.retire_session(member);
        self.streams.remove(&member);
        self.waits.cancel(member);
        self.wait_claims
            .retain(|(sender, target), _| *sender != member && *target != member);
        self.settlement_order.remove(&member);
        self.latest_report.remove(&member);
        if let Some(owner) = &mut self.managed {
            owner.wakes.forget(member);
            owner.model_inputs.remove(member);
            owner.redirects.remove(member);
            owner.worker_received.remove(&member);
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn begin_close_worker(
        &mut self,
        member: MemberId,
    ) -> Result<Status, ManagedFault> {
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        self.setups.cancel(member);
        Ok(managed.members.begin_close(worker_id(member)?)?)
    }

    pub(in crate::run_engine::session::team_sessions) fn close_worker(
        &mut self,
        member: MemberId,
        stamp: &Stamp,
        retain: bool,
    ) -> Result<Close, ManagedFault> {
        let previous = self.close_worker_state(member, stamp, (true, retain))?;
        let ready = self
            .managed
            .as_mut()
            .ok_or(WireFault::Run(Fault::InvalidConfig))?
            .ready(Some(stamp))?;
        Ok(Close { previous, ready })
    }

    pub(super) fn close_worker_state(
        &mut self,
        member: MemberId,
        stamp: &Stamp,
        (report_cancelled, retain): (bool, bool),
    ) -> Result<Status, ManagedFault> {
        let session = self
            .sessions
            .get(&member)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if session.active.is_some() || session.compaction.is_some() {
            return Err(WireFault::Run(Fault::AlreadyStarted).into());
        }
        let owner = self.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let cancelled = !owner.members.draining(worker_id(member)?)
            && self.retire_closed_inputs(member, stamp, report_cancelled)?;
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let previous = managed.close_member(member, Some(stamp))?;
        if cancelled {
            self.publish_closed_worker_wake(member)?;
        }
        self.reoffer(member, stamp)?;
        if !retain {
            self.detach_worker(member)?;
            self.sessions.remove(&member);
            self.streams.remove(&member);
            self.removed.push(member);
        }
        self.setup_finished(member, Attempt::Cancelled, stamp)?;
        self.deliver_batch_coverage(member, Some((Status::Closed, false)), Some(stamp))?;
        if report_cancelled {
            self.tell_lead_at_once(stamp)?;
        }
        Ok(previous)
    }

    pub(in crate::run_engine::session::team_sessions) fn close_unstarted_setups(
        &mut self,
        workers: std::collections::BTreeSet<MemberId>,
        stamp: &Stamp,
    ) -> Result<(), ManagedFault> {
        if workers.is_empty() {
            return Ok(());
        }
        for &worker in &workers {
            self.begin_close_worker(worker)?;
        }
        for worker in workers {
            self.close_worker_state(worker, stamp, (false, false))?;
            self.setup_cancels.push(worker);
        }
        self.newly_ready.retain(|worker| self.sessions.contains_key(worker));
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        self.newly_ready.extend(owner.ready(Some(stamp))?);
        Ok(())
    }
}

#[derive(Clone, Copy, serde::Deserialize, serde::Serialize, Eq, Ord, PartialEq, PartialOrd)]
#[serde(transparent)]
pub(in crate::run_engine::session::team_sessions) struct CancellationId(u32);

#[derive(Clone, Copy)]
pub(in crate::run_engine::session::team_sessions) enum CloseMode {
    Lean,
    Legacy { cancel: bool },
}

impl CloseMode {
    fn render(self, value: serde_json::Value) -> Result<ToolOutcome, ManagedFault> {
        match self {
            Self::Lean => controls::rendered(value),
            Self::Legacy { .. } => controls::indented(value),
        }
    }
}

pub(in crate::run_engine::session::team_sessions) struct ClosingWorker {
    caller: MemberId,
    effect: EffectId,
    target: MemberId,
    name: String,
    mode: CloseMode,
    previous: Status,
}

#[derive(Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine::session::team_sessions) struct Cancel {
    pub(in crate::run_engine::session::team_sessions) cancellation: CancellationId,
    pub(in crate::run_engine::session::team_sessions) target: MemberId,
}

impl TeamRun {
    pub(in crate::run_engine::session::team_sessions) fn close_from_model(
        &mut self,
        (caller, effect): (MemberId, EffectId),
        (name, mode): (&str, CloseMode),
        stamp: &Stamp,
    ) -> Result<LocalResult, ManagedFault> {
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let Some((worker, target)) = managed.worker_address(name) else {
            let noun = match mode {
                CloseMode::Lean => "worker",
                CloseMode::Legacy { .. } => "managed worker",
            };
            return Ok(LocalResult::Complete(Box::new(controls::failure(
                "TOOL_FAILED",
                format!("unknown {noun} '{name}'"),
            ))));
        };
        if target == caller {
            return Ok(LocalResult::Complete(Box::new(controls::failure(
                "TOOL_FAILED",
                "cannot close the current worker".into(),
            ))));
        }
        let previous = managed
            .members
            .status(worker)
            .ok_or(super::RosterFault::UnknownWorker)?;
        let busy = matches!(previous, Status::Pending | Status::Running);
        if busy && let Some(refusal) = blocked_close(name, previous, mode, managed.protected_workers) {
            return Ok(LocalResult::complete(mode.render(refusal)?));
        }
        let lifecycle = self
            .sessions
            .get(&target)
            .is_some_and(|session| session.lifecycle.is_some());
        if !busy && !lifecycle {
            return Ok(LocalResult::complete(self.finish_model_close(
                (target, name),
                (mode, previous),
                stamp,
            )?));
        }
        self.setups.cancel(target);
        managed.members.begin_close(worker)?;
        let cancellation = self.next_cancellation()?;
        self.pending_close.insert(
            cancellation,
            ClosingWorker {
                caller,
                effect,
                target,
                name: name.into(),
                mode,
                previous,
            },
        );
        Ok(LocalResult::Cancel(Cancel { cancellation, target }))
    }

    pub(super) fn next_cancellation(&mut self) -> Result<CancellationId, WireFault> {
        let id = CancellationId(self.next_cancellation);
        self.next_cancellation = self
            .next_cancellation
            .checked_add(1)
            .ok_or(WireFault::Run(Fault::IdExhausted))?;
        Ok(id)
    }

    pub(in crate::run_engine::session::team_sessions) fn settle_model_close(
        &mut self,
        caller: MemberId,
        cancellation: CancellationId,
        stamp: &Stamp,
    ) -> Result<(EffectId, ToolOutcome), ManagedFault> {
        if !self
            .pending_close
            .get(&cancellation)
            .is_some_and(|worker| worker.caller == caller)
        {
            return Err(WireFault::Run(Fault::CompletionOrder).into());
        }
        let ClosingWorker {
            effect,
            target,
            name,
            mode,
            previous,
            ..
        } = self
            .pending_close
            .remove(&cancellation)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let result = self.finish_model_close((target, &name), (mode, previous), stamp)?;
        Ok((effect, result))
    }

    fn finish_model_close(
        &mut self,
        (target, name): (MemberId, &str),
        (mode, previous): (CloseMode, Status),
        stamp: &Stamp,
    ) -> Result<ToolOutcome, ManagedFault> {
        let session = self
            .sessions
            .get(&target)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if session.active.is_some() || session.compaction.is_some() {
            return Err(WireFault::Run(Fault::AlreadyStarted).into());
        }
        let cancelled = self.retire_closed_inputs(target, stamp, true)?;
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        managed.close_member(target, Some(stamp))?;
        self.newly_ready.extend(managed.ready(Some(stamp))?);
        if cancelled {
            self.publish_closed_worker_wake(target)?;
        }
        self.reoffer(target, stamp)?;
        self.detach_worker(target)?;
        self.sessions.remove(&target);
        self.streams.remove(&target);
        self.removed.push(target);
        self.setup_finished(target, Attempt::Cancelled, stamp)?;
        self.deliver_batch_coverage(target, Some((Status::Closed, false)), Some(stamp))?;
        self.tell_lead_at_once(stamp)?;
        mode.render(match mode {
            CloseMode::Lean => json!({"target":name,"closed":true}),
            CloseMode::Legacy { .. } => json!({"worker":name,"closed":true,"previousStatus":previous}),
        })
    }

    pub(super) fn retire_closed_inputs(
        &mut self,
        member: MemberId,
        stamp: &Stamp,
        report_cancelled: bool,
    ) -> Result<bool, ManagedFault> {
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let worker = worker_id(member)?;
        let discarded = owner.model_inputs.cancel_queued(member);
        owner.redirects.remove(member);
        let unresolved = owner
            .members
            .status(worker)
            .is_some_and(|status| matches!(status, Status::Pending | Status::Running));
        let mut cancelled = false;
        if let Some(generation) = owner.members.generation(worker).filter(|_| unresolved) {
            owner.model_inputs.settle(member, generation);
            let report = if report_cancelled && !owner.closing {
                let leaving = owner.members.leaving(worker).filter(|_| owner.collaboration.is_none());
                owner.leaving.extend(leaving.map(|[name, agent]| (name, agent)));
                owner.members.cancelled_report(worker)?.map(Arc::new)
            } else {
                None
            };
            cancelled = report.is_some();
            self.retire_input_report((member, generation), Retirement::Settled(report), Some(stamp))?;
        }
        for generation in discarded {
            self.retire_input_report((member, generation), Retirement::Removed, Some(stamp))?;
        }
        Ok(cancelled)
    }

    /// Closing a worker ends the wait of the reports for the next step of a running lead.
    pub(super) fn tell_lead_at_once(&mut self, stamp: &Stamp) -> Result<(), ManagedFault> {
        let Some(managed) = self.managed.as_mut().filter(|owner| !owner.closing) else {
            return Ok(());
        };
        if let Some(lead) = self.sessions.get_mut(&MemberId::LEAD) {
            managed.deliver_to_lead(lead, Some(stamp))
        } else {
            managed.lead_run.untold = true;
            Ok(())
        }
    }

    /// A call of the lead holds its session. The lead hears about the workers that the call has closed after it.
    pub(in crate::run_engine::session::team_sessions) fn tell_caller(
        &mut self,
        session: &mut JsonSession,
        stamp: &Stamp,
    ) -> Result<(), ManagedFault> {
        if let Some(managed) = &mut self.managed {
            if std::mem::take(&mut managed.lead_run.untold) {
                managed.deliver_to_lead(session, Some(stamp))?;
            }
            if let Some(coverage) = managed.push_batches.immediate.take() {
                managed.report_coverage(session, coverage, Some(stamp))?;
            }
        }
        Ok(())
    }

    pub(super) fn publish_closed_worker_wake(&mut self, member: MemberId) -> Result<(), ManagedFault> {
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if owner.closing
            || !owner.automatic_lead
            || !owner.rouses(member)
            || !owner.notices.pending()
            || owner.others_rouse(member)
        {
            return Ok(());
        }
        let lead_active = self
            .sessions
            .get(&MemberId::LEAD)
            .is_none_or(|lead| lead.active.is_some());
        // A running lead reads the report in this run. When the run fails first, the next one reads it.
        if lead_active {
            return Ok(());
        }
        owner.lead_run.owed = true;
        // A join tells the observers itself when it wakes the lead.
        owner.lead_run.report_wake = !owner.lead_join.active();
        self.wake_lead |= !owner.lead_join.active();
        Ok(())
    }
}

fn blocked_close(name: &str, status: Status, mode: CloseMode, protected: bool) -> Option<serde_json::Value> {
    match mode {
        CloseMode::Lean => protected.then(|| {
            json!({
                "target": name, "closed": false, "status": "running", "error": "Wait for this worker to finish."
            })
        }),
        CloseMode::Legacy { cancel } => (protected || !cancel).then(|| {
            let base = concat!(
                "The worker has not finished its final report. ",
                "Use wait_agents and read its completed result before closing."
            );
            let suffix = if protected {
                " Model cancellation is disabled by the host."
            } else {
                " To deliberately abandon this work, call close_agent with cancelRunning: true."
            };
            json!({"worker":name,"closed":false,"status":status,"instruction":format!("{base}{suffix}")})
        }),
    }
}
