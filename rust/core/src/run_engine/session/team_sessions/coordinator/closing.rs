//! Team close reserves all cancellations before any host operation can settle.
use super::super::controls::{self, LocalResult};
use super::super::{wait_model_inputs::Retirement, worker_setup::continuations::Attempt};
use super::{Close, Fault, ManagedFault, MemberId, Stamp, Status, TeamRun, WireFault, encode, member_id, worker_id};
use crate::run_engine::{EffectId, ToolOutcome};
use serde_json::json;
use std::sync::Arc;

impl TeamRun {
    pub(in crate::run_engine::session::team_sessions) fn forget_cancelled(&mut self, member: MemberId) {
        self.sessions.remove(&member);
        self.streams.remove(&member);
        self.waits.cancel(member);
        self.wait_claims
            .retain(|(sender, target), _| *sender != member && *target != member);
        self.settlement_order.remove(&member);
        self.latest_report.remove(&member);
        if let Some(owner) = &mut self.managed {
            owner.model_inputs.remove(member);
            owner.redirects.remove(member);
            owner.worker_received.remove(&member);
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn begin_close_worker(
        &mut self,
        member: MemberId,
    ) -> Result<String, ManagedFault> {
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        self.setups.cancel(member);
        Ok(encode(&managed.members.begin_close(worker_id(member)?)?)?)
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

    fn close_worker_state(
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
        let cancelled = self.retire_closed_inputs(member, stamp, report_cancelled)?;
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let previous = managed.members.close(worker_id(member)?)?;
        managed.progress_driver.activity.remove(member);
        if cancelled {
            managed.timeline.worker_settled(member, (Status::Closed, false));
            managed
                .timeline
                .observe_settlement(member, (Status::Closed, false), stamp);
        }
        managed.timeline.observe_close(member, stamp);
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
        if cancelled {
            self.flush_lead_notices(Some(stamp))?;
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

    pub(in crate::run_engine) fn begin_dispose(&mut self, stamp: &Stamp) -> Result<(), ManagedFault> {
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if managed.closing {
            return Ok(());
        }
        managed.closing = true;
        managed.lead_wake_pending = false;
        for worker in managed.members.open_ids().collect::<Vec<_>>() {
            let member = member_id(worker)?;
            let (running, limit) = managed.members.observed_capacity();
            let preparing = self.setups.pending_count();
            // An admitted worker holds a slot until settlement. Its eventual
            // completion is suppressed after begin_close, so publish the release
            // here. Queued and preparing workers never acquired that slot.
            if !managed.timeline.awaits_admission(member) && managed.pending(member) {
                managed.timeline.worker_settled(member, (Status::Closed, false));
                managed
                    .timeline
                    .observe_settlement(member, (Status::Closed, false), stamp);
            }
            managed.timeline.reject_spawn(
                (member, super::super::timeline::SpawnRejection::Aborted),
                (running.saturating_sub(preparing), preparing, limit),
                stamp,
            );
            self.setups.cancel(member);
            managed.members.begin_close(worker)?;
        }
        Ok(())
    }

    pub(in crate::run_engine) fn finish_dispose(&mut self) -> Result<(), ManagedFault> {
        if self
            .sessions
            .values()
            .any(|session| session.active.is_some() || session.compaction.is_some())
        {
            return Err(WireFault::Run(Fault::AlreadyStarted).into());
        }
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if !managed.closing {
            return Err(WireFault::Run(Fault::CompletionOrder).into());
        }
        for worker in managed.members.open_ids() {
            managed.timeline.detach(member_id(worker)?);
        }
        managed.timeline.detach(MemberId::LEAD);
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
        let Some(worker) = managed.members.lookup(name) else {
            return Ok(LocalResult::Complete(Box::new(controls::failure(
                "TOOL_FAILED",
                format!("unknown worker '{name}'"),
            ))));
        };
        let target = member_id(worker)?;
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
            return Ok(LocalResult::complete(controls::rendered(refusal)?));
        }
        if !busy {
            return Ok(LocalResult::complete(self.finish_model_close(
                (caller, target, name),
                (mode, previous),
                stamp,
            )?));
        }
        let cancellation = CancellationId(self.next_cancellation);
        self.next_cancellation = self
            .next_cancellation
            .checked_add(1)
            .ok_or(WireFault::Run(Fault::IdExhausted))?;
        self.setups.cancel(target);
        managed.members.begin_close(worker)?;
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
        let result = self.finish_model_close((caller, target, &name), (mode, previous), stamp)?;
        Ok((effect, result))
    }

    fn finish_model_close(
        &mut self,
        (caller, target, name): (MemberId, MemberId, &str),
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
        // The lead receives its own close result directly. Preserve the
        // cancellation for parked waiters and retained pages, without also
        // scheduling a synthesis run for the same acknowledgement.
        if cancelled
            && caller == MemberId::LEAD
            && let Some(frame) = self.latest_report.get(&target)
        {
            managed.notices.claim(frame.report.id);
        }
        managed.members.close(worker_id(target)?)?;
        managed.progress_driver.activity.remove(target);
        managed.timeline.observe_close(target, stamp);
        self.newly_ready.extend(managed.ready(Some(stamp))?);
        if cancelled {
            self.publish_closed_worker_wake(target)?;
        }
        self.detach_worker(target)?;
        self.sessions.remove(&target);
        self.streams.remove(&target);
        self.removed.push(target);
        self.setup_finished(target, Attempt::Cancelled, stamp)?;
        if cancelled && self.sessions.contains_key(&MemberId::LEAD) {
            self.flush_lead_notices(Some(stamp))?;
        }
        controls::rendered(match mode {
            CloseMode::Lean => json!({"target":name,"closed":true}),
            CloseMode::Legacy { .. } => json!({"worker":name,"closed":true,"previousStatus":previous}),
        })
    }

    fn retire_closed_inputs(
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

    fn publish_closed_worker_wake(&mut self, member: MemberId) -> Result<(), ManagedFault> {
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if owner.closing
            || !owner.automatic_lead
            || !owner.lead_driven.contains(&member)
            || !owner.notices.pending()
            || owner.lead_driven.iter().any(|id| *id != member && owner.pending(*id))
        {
            return Ok(());
        }
        let lead_active = self
            .sessions
            .get(&MemberId::LEAD)
            .is_none_or(|lead| lead.active.is_some());
        if owner.lead_join.active() || lead_active {
            owner.lead_wake_pending = true;
        } else {
            self.wake_lead = true;
        }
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
