//! Close each announced or queued tool call before an interrupted turn ends. The callbacks of a call
//! that had started still hear that it was cancelled.
use super::{Action, AgentRun, BatchCall, Fault, Pending, Phase, SlotId, Step, ToolCall, Transition, announce_tool};
use crate::run_engine::{
    FailureDiagnostic, Reason,
    failure_span::{BatchEnd, HostFailure},
    observation::hooks::Hook,
    report::Status,
    thrown::{Thrown, cancelled},
    tool_after::{PostBatch, ResultRow, Stage},
};

impl AgentRun {
    /// The abort can come before the host started the pending call, or after it.
    pub(in crate::run_engine) fn place_pending_tool(&mut self, performed: bool) {
        let ([pending], Phase::ScheduledTools(scheduled)) = (self.pending.as_slice(), &mut self.phase) else {
            return;
        };
        match pending {
            Pending::StartTool(_, slot) | Pending::ExecuteTool(_, slot) if performed => {
                if !scheduled.started.contains(slot) {
                    scheduled.started.push(*slot);
                }
            }
            Pending::SettleTools(_, Some(slot)) if !performed => scheduled.started.retain(|other| other != slot),
            Pending::ToolAfter(..) if !performed => self.forget_result_wave(),
            _ => (),
        }
    }

    /// Whether an effect belongs to calls that end only because the run ends.
    pub(in crate::run_engine) fn cuts_off(&self) -> bool {
        let aborted = matches!(&self.phase, Phase::ScheduledTools(scheduled) if scheduled.aborted);
        aborted || self.told.cut_off.is_some()
    }

    /// A synchronous abort from a body still lets the scheduler prepare the
    /// following calls. Their modes decide where the announcements go.
    fn interrupt_launch(&mut self, step: &mut Step, performed: bool) -> Result<bool, Fault> {
        let action = match self.pending.as_slice() {
            [Pending::StartTool(_, slot)] => {
                let slot = *slot;
                Transition::Rust(self.scheduled()?.queue.started(slot)?)
            }
            [Pending::PrepareTool(_, slot)] if !performed => {
                let slot = *slot;
                let Some(next) = self.scheduled()?.deferred.take() else {
                    return Ok(false);
                };
                // The original preparation already opened its ledger entry.
                self.prepare_action(step, slot, next.call)?
            }
            _ => return Ok(false),
        };
        let batch = self.scheduled()?;
        batch.aborted = true;
        // An undelivered recovery or refusal is cancelled too. The signal can have
        // reached the host after announcement but before dispatch of the first body.
        let started = std::mem::take(&mut batch.started);
        for slot in batch.calls.keys() {
            let result = super::ToolOutcome {
                admitted: started.contains(slot),
                ..cancelled()
            };
            batch.ready_results.insert(*slot, result.into());
        }
        match action {
            Transition::Rust(next) => self.issue_action(step, next)?,
            Transition::Host(effect) => step.effects.push(*effect),
            Transition::Published => (),
        }
        Ok(true)
    }

    /// Cut off the calls of the open batch. Returns whether there was one. It then also ends the run,
    /// if a callback still hears of its call only behind that.
    pub(in crate::run_engine) fn abort_tools(&mut self, step: &mut Step, performed: bool) -> Result<bool, Fault> {
        let queue = match &mut self.phase {
            Phase::Tools(queue) => std::mem::take(queue),
            Phase::ScheduledTools(_) => {
                if std::mem::take(&mut step.cut_off_hook) {
                    // This hook ended in front of the calls that end now.
                    let code = self.told.cut_off.as_ref().and_then(FailureDiagnostic::code);
                    self.ledger.fail(code);
                }
                if !self.scheduled()?.aborted && self.interrupt_launch(step, performed)? {
                    return Ok(true);
                }
                return self.cut_batch(step, performed, None).map(|()| true);
            }
            _ => return Ok(false),
        };
        let running = self.pending.iter().filter_map(|pending| match pending {
            Pending::Tool(_, call) => Some(call.clone()),
            _ => None,
        });
        let mut batch = Vec::new();
        for call in running.collect::<Vec<_>>() {
            batch.push(self.cancel_tool(step, call, true)?);
        }
        for call in queue {
            announce_tool(step, &call, self.config.emit_events);
            batch.push(self.cancel_tool(step, call, false)?);
        }
        if batch.is_empty() {
            return Ok(false);
        }
        self.end_aborted_tools(step, batch).map(|()| true)
    }

    /// The run ends on an error in front of calls that still run. They stop first, and their callbacks
    /// hear that they were cancelled.
    pub(in crate::run_engine) fn end_started(&mut self, step: &mut Step, end: BatchEnd) -> Result<(), Fault> {
        let late = self.told.aborted || self.told.cut_off.is_some();
        let open = match &mut self.phase {
            Phase::ScheduledTools(scheduled) if scheduled.failure.is_none() && scheduled.post.is_none() => {
                scheduled.queue.close()
            }
            _ => None,
        };
        let Some(Action::Publish { slots }) = open else {
            self.end_batch(step, end);
            return Ok(());
        };
        let scheduled = self.scheduled()?;
        let waiting = scheduled.waiting_slot();
        // A call that waits for its permission stays open.
        scheduled
            .calls
            .retain(|slot, _| slots.contains(slot) || waiting == Some(*slot));
        scheduled.failure = Some(end);
        if late {
            // The host waited for the calls already.
            return self.cut_batch(step, true, None);
        }
        self.issue_action(step, Action::Publish { slots })
    }

    /// `deaf` names a call whose callback ignored the abort.
    fn cut_batch(&mut self, step: &mut Step, performed: bool, deaf: Option<(String, Thrown)>) -> Result<(), Fault> {
        let policies = self.review_policies();
        let catalog = std::sync::Arc::clone(&self.tool_catalog);
        let legacy_errors = self.config.legacy_tool_errors;
        let shown = cancelled().project(legacy_errors)?;
        let plain = cancelled().project(true)?;
        let scheduled = self.scheduled()?;
        // A second abort leaves nobody who could still hear of a call.
        let alone = std::mem::replace(&mut scheduled.aborted, true) && deaf.is_none();
        let ends = scheduled.failure.is_some();
        if let Some((call, thrown)) = &deaf {
            let end = || BatchEnd::Host(thrown.clone().ends_run(Some(call)));
            scheduled.failure.get_or_insert_with(end);
        }
        let mut rows = Vec::new();
        let mut unheard = Vec::new();
        unheard.extend(scheduled.group.first.take().map(|(_, call)| call));
        unheard.extend(scheduled.deferred.take().map(|deferred| deferred.call));
        if let Some((mut post, action)) = scheduled.post.take() {
            rows = post.cut_off(performed);
            if let Action::Prepare { call, .. } = action {
                unheard.push(call);
            }
        }
        unheard.extend(scheduled.queue.unannounced());
        let waiting = scheduled.waiting_slot().filter(|_| scheduled.failure.is_some());
        let calls = std::mem::take(&mut scheduled.calls).into_iter();
        let (open, calls): (Vec<_>, Vec<_>) = calls.partition(|(slot, _)| waiting == Some(*slot));
        scheduled.calls.extend(open);
        for (slot, call) in calls {
            let started = scheduled.started.contains(&slot);
            let args = scheduled.post_args.remove(&slot).filter(|_| started);
            let mut row = ResultRow::cut(call, started, Stage::Cut, shown.clone());
            row.capability = args.map(|args| (slot, args));
            rows.push(row);
        }
        if !ends {
            rows.extend(
                unheard
                    .into_iter()
                    .map(|call| ResultRow::cut(call, false, Stage::Unheard, shown.clone())),
            );
        }
        for row in &mut rows {
            if row.stage == Stage::Open {
                row.stage = Stage::Cut;
            }
            let ignored = deaf.as_ref().filter(|(call, _)| *call == row.call.call_id);
            row.capability = row.capability.filter(|_| !alone && ignored.is_none());
            row.unshared = None;
            row.control = catalog.get(&row.call.tool_name).is_some_and(|tool| tool.local);
            let reviewed = row.capability.is_some();
            row.result = match ignored {
                Some((_, thrown)) => thrown.result(legacy_errors)?,
                None if reviewed => plain.clone(),
                None => shown.clone(),
            };
        }
        self.review_rows(step, PostBatch::new(rows, policies), Action::Finished)
    }

    /// The run ends behind the results of an aborted batch.
    pub(super) fn end_aborted_tools(&mut self, step: &mut Step, calls: Vec<BatchCall>) -> Result<(), Fault> {
        if self.end_aborted_batch(step, calls)? {
            return Ok(());
        }
        self.consider_terminal(step, Reason::Aborted)
    }

    /// The run ends on the error of a call. The caller can have aborted it before.
    pub(super) fn end_failed_batch(&mut self, step: &mut Step, end: BatchEnd, aborted: bool) {
        self.told.aborted |= aborted;
        self.end_batch(step, end);
        mark_deaf(step, aborted);
    }

    /// End the run on an error of the host. A callback that ignored the abort leaves a failed
    /// result of its tool, unless the call still waits for its permission.
    pub(in crate::run_engine) fn fail_callback(
        &mut self,
        step: &mut Step,
        failure: HostFailure,
        slot: Option<SlotId>,
    ) -> Result<(), Fault> {
        let thrown = Thrown::retained(failure.error, failure.diagnostic);
        let deaf = thrown.ignored_abort();
        // The abort of the caller came first.
        self.told.threw_late |= deaf && self.told.cut_off.is_some();
        let Some(call) = self.running_call(slot).filter(|_| deaf) else {
            self.end_started(step, BatchEnd::Host(thrown.ends_run(None)))?;
            mark_deaf(step, deaf);
            return Ok(());
        };
        if matches!(self.phase, Phase::ScheduledTools(_)) {
            self.place_pending_tool(true);
            return self.cut_batch(step, true, Some((call.call_id, thrown)));
        }
        let result = thrown.result(self.config.legacy_tool_errors)?;
        let failure = thrown.ends_run(Some(&call.call_id));
        self.publish_tool_result(step, call, (result, (true, false)))?;
        self.fail_host(step, failure);
        mark_deaf(step, deaf);
        Ok(())
    }

    /// The call in the slot that the host names, or the first started call without a result.
    fn running_call(&self, slot: Option<SlotId>) -> Option<ToolCall> {
        // A call without callbacks around it runs as the only effect.
        if let [Pending::Tool(_, call)] = self.pending.as_slice() {
            return Some(call.clone());
        }
        let Phase::ScheduledTools(scheduled) = &self.phase else {
            return None;
        };
        if let Some(call) = slot.and_then(|slot| scheduled.calls.get(&slot)) {
            return Some(call.clone());
        }
        if let [Pending::ExecuteTool(_, slot)] = self.pending.as_slice() {
            return scheduled.calls.get(slot).cloned();
        }
        if scheduled.waiting_call().is_some() {
            return None;
        }
        let post = scheduled.post.as_ref().and_then(|(post, _)| post.waiting());
        let started = || {
            scheduled
                .calls
                .iter()
                .find(|(slot, _)| scheduled.started.contains(slot))
        };
        post.or_else(|| started().map(|(_, call)| call)).cloned()
    }

    fn cancel_tool(&mut self, step: &mut Step, call: ToolCall, admitted: bool) -> Result<BatchCall, Fault> {
        let result = cancelled().project(self.config.legacy_tool_errors)?;
        let row = BatchCall::of(&call, true);
        self.publish_tool_result(step, call, (result, (admitted, false)))?;
        Ok(row)
    }

    /// The hook behind a tool batch also hears about one that an abort cut off, and then the
    /// abort ends it like any other hook. Returns whether there is such a hook.
    pub(in crate::run_engine) fn end_aborted_batch(
        &mut self,
        step: &mut Step,
        calls: Vec<BatchCall>,
    ) -> Result<bool, Fault> {
        if self.config.hooks.after_tool_batch || self.observes_tool_batch() {
            self.phase = Phase::AfterToolBatch(None);
            self.announce_batch(step, calls, true)?;
            return Ok(true);
        }
        if self.lifecycle.is_some() {
            self.tallies.hooks.record(Status::Aborted);
            self.told.imply_cut_off(Hook::AfterToolBatch);
            step.cut_off_hook = true;
            self.abort_hook(step);
            return Ok(true);
        }
        self.emit_step_end(step);
        self.budget.used_tools = true;
        Ok(false)
    }
}

/// The abort ended the turn, although the error says what ignored it.
const fn mark_deaf(step: &mut Step, deaf: bool) {
    if let Some(outcome) = &mut step.done {
        outcome.hook_aborted |= deaf;
    }
}
