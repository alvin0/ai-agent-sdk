//! Translate the ordered tool scheduler into host effect batches.
mod around;
mod cancelled;
mod guards;
mod launch;
mod local;
mod post;
mod preparation;
mod timing;
use super::{
    AgentRun, BatchCall, Completion, Effect, Fault, Pending, Phase, Reason, SlotId, Step, ToolCall, ToolOutcome,
    ToolPreparation,
    loop_guard::{Key, Round, Warning},
    protocol::{ToolFailure, ToolSettlementOutcome},
    tool_after::PostBatch,
    tool_batch::{Action, Fault as BatchFault, HostValueId, Mode, Preparation, ToolBatch},
    tool_policy_driver::ToolPolicy,
    turn::announce_tool,
};
use std::collections::BTreeMap;

pub(super) struct ScheduledTools {
    single: bool,
    queue: ToolBatch,
    calls: BTreeMap<SlotId, ToolCall>,
    ready_results: BTreeMap<SlotId, ToolSettlementOutcome>,
    publishing: Vec<SlotId>,
    deadlines: BTreeMap<SlotId, super::tool_deadline::ToolDeadline>,
    pipeline: std::collections::BTreeSet<SlotId>,
    conclusion: Option<String>,
    observed: Vec<BatchCall>,
    advice: Vec<Warning>,
    guard: Round,
    /// An acknowledged start has already deployed the callback, so later prepare effects can overlap it.
    started: Vec<SlotId>,
    checkpoint: Option<(SlotId, HostValueId)>,
    around: Option<Box<super::tool_around_wave::Wave>>,
    post_args: BTreeMap<SlotId, HostValueId>,
    post: Option<(PostBatch, Action, Option<super::failure_span::HostFailure>)>,
    pub(super) authorization: Option<(ToolPolicy, Mode)>,
}

impl ScheduledTools {
    pub(super) fn call_named(&self, id: &str) -> Option<&ToolCall> {
        self.calls.values().find(|call| call.call_id == id)
    }

    fn decline(&mut self, slot: SlotId, call: ToolCall, result: ToolOutcome) -> Result<Transition, Fault> {
        self.calls.insert(slot, call);
        self.ready_results.insert(slot, result.into());
        Ok(Transition::Rust(self.queue.prepared(slot, Preparation::Declined)?))
    }
}

enum Transition {
    Host(Effect),
    Rust(Action),
    Published,
}

impl From<BatchFault> for Fault {
    fn from(value: BatchFault) -> Self {
        match value {
            BatchFault::InvalidLimit => Self::InvalidConfig,
            BatchFault::WrongPhase => Self::CompletionKind,
            BatchFault::SlotMismatch => Self::CompletionOrder,
            BatchFault::TooManyCalls => Self::IdExhausted,
        }
    }
}

impl AgentRun {
    pub(super) fn schedule_tools(&mut self, step: &mut Step, calls: Vec<ToolCall>) -> Result<(), Fault> {
        let limit = usize::try_from(self.config.max_parallel).unwrap_or(usize::MAX);
        let keys = calls
            .iter()
            .map(|call| Key::new(call.tool_name.clone(), &call.raw_arguments))
            .collect();
        self.begin_deep_batch(&calls);
        let gate = (!self.confirmation_window(), self.work_time_spent());
        let guard = self.loop_guard.round(keys, gate);
        let single = calls.len() == 1;
        let mut queue = ToolBatch::new(calls, limit)?;
        let action = queue.next()?;
        self.phase = Phase::ScheduledTools(Box::new(ScheduledTools {
            single,
            queue,
            calls: BTreeMap::new(),
            ready_results: BTreeMap::new(),
            publishing: Vec::new(),
            deadlines: BTreeMap::new(),
            pipeline: std::collections::BTreeSet::new(),
            conclusion: None,
            observed: Vec::new(),
            advice: Vec::new(),
            guard,
            started: Vec::new(),
            checkpoint: None,
            around: None,
            post_args: BTreeMap::new(),
            post: None,
            authorization: None,
        }));
        self.issue_action(step, action)
    }

    pub(super) fn continue_tools(&mut self, step: &mut Step, completions: Vec<Completion>) -> Result<(), Fault> {
        let reply = completions.into_iter().next().ok_or(Fault::CompletionCount)?;
        if matches!(reply, Completion::ToolDeadline { .. }) {
            return self.continue_pipeline_timeout(step);
        }
        let action = match (self.pending.as_slice(), reply) {
            ([Pending::ExclusiveProgram(_, slot)], Completion::ToolPrepared { preparation, .. }) => {
                return self.reject_exclusive_program(step, *slot, preparation);
            }
            ([Pending::PrepareTool(_, slot)], Completion::ToolPrepared { preparation, .. }) => {
                return self.continue_tool_preparation(step, *slot, preparation);
            }
            ([Pending::ToolPolicy(_, slot)], Completion::ToolPolicy { receipts, .. }) => {
                return self.continue_authorization(step, *slot, receipts);
            }
            ([Pending::ToolAfter(_, slot)], Completion::ToolAfter { review, hook, .. }) => {
                let slot = *slot;
                if let Some(review) = self.merge_review(step, review, hook)? {
                    return self.continue_post_batch(step, slot, review);
                }
                return Ok(());
            }
            ([Pending::UserInput(_, slot)], Completion::UserInputSettled { answer, .. }) => {
                return self.receive_clarification(step, *slot, answer);
            }
            ([Pending::ToolErrorRendered(_)], Completion::ToolErrorRendered { text, .. }) => {
                return self.resume_tool_error_render(step, text);
            }
            ([Pending::SpillToolOutput(_)], Completion::ToolOutputSpilled { record, .. }) => {
                return self.resume_tool_spill(step, record);
            }
            ([Pending::CheckpointTool(_, slot)], Completion::ToolCheckpoint { failure, .. }) => {
                return self.complete_tool_checkpoint(step, *slot, failure);
            }
            ([Pending::StartTool(_, slot)], Completion::ToolStarted { .. }) => {
                let slot = *slot;
                let scheduled = self.scheduled()?;
                let next = scheduled.queue.started(slot)?;
                scheduled.started.push(slot);
                next
            }
            ([Pending::ExecuteTool(_, slot)], Completion::Tool { result, .. }) => {
                let slot = *slot;
                let scheduled = self.scheduled()?;
                scheduled.ready_results.insert(slot, (*result).into());
                scheduled.queue.started(slot)?
            }
            ([Pending::ContinueAround(_)], Completion::AroundReceived { receipts, .. }) => {
                return self.continue_around(step, receipts);
            }
            ([Pending::SettleTools(_)], Completion::ToolsSettled { results, .. }) => {
                let Some(next) = self.settle_tools(step, results)? else {
                    return Ok(());
                };
                next
            }
            _ => return Err(Fault::CompletionKind),
        };
        self.issue_action(step, action)
    }

    pub(super) fn scheduled(&mut self) -> Result<&mut ScheduledTools, Fault> {
        let Phase::ScheduledTools(scheduled) = &mut self.phase else {
            return Err(Fault::CompletionKind);
        };
        Ok(scheduled)
    }

    pub(super) fn scheduled_call_id(&mut self, slot: SlotId) -> Result<String, Fault> {
        self.scheduled()?
            .calls
            .get(&slot)
            .map(|call| call.call_id.clone())
            .ok_or(Fault::CompletionOrder)
    }

    pub(super) fn policy_name(&mut self, slot: SlotId) -> Result<String, Fault> {
        self.scheduled()?
            .calls
            .get(&slot)
            .map(|call| call.tool_name.clone())
            .ok_or(Fault::CompletionOrder)
    }

    pub(super) fn apply_authorization(
        &mut self,
        step: &mut Step,
        slot: SlotId,
        outcome: Result<(HostValueId, Mode), ToolFailure>,
    ) -> Result<(), Fault> {
        let scheduled = self.scheduled()?;
        let preparation = match outcome {
            Ok((args, mode)) => Preparation::Allowed { args, mode },
            Err(error) => {
                scheduled.ready_results.insert(
                    slot,
                    ToolOutcome {
                        error: Some(error),
                        ..ToolOutcome::default()
                    }
                    .into(),
                );
                Preparation::Declined
            }
        };
        let action = scheduled.queue.prepared(slot, preparation)?;
        self.issue_action(step, action)
    }

    fn issue_action(&mut self, step: &mut Step, mut action: Action) -> Result<(), Fault> {
        loop {
            let transition = match action {
                Action::Prepare { .. } if !self.ledger.start_tools(1) => return Ok(()),
                Action::Prepare { slot, call } => self.prepare_action(step, slot, call)?,
                Action::Start { slot, args } => Transition::Host(self.start_tool(slot, args)?),
                Action::Execute { slot, tool } => {
                    let call = self
                        .scheduled()?
                        .calls
                        .get(&slot)
                        .cloned()
                        .ok_or(Fault::CompletionOrder)?;
                    Transition::Host(Effect::ExecuteTool {
                        id: self.next_id()?,
                        slot,
                        tool,
                        call,
                        step: self.steps,
                        turn: self.config.turn,
                    })
                }
                Action::Local { slot } => self.complete_local_tool(step, slot)?,
                Action::Publish { slots } => self.publish_action(step, slots)?,
                Action::Finished => return self.finish_action(step),
            };
            match transition {
                Transition::Host(effect) => {
                    step.effects.push(effect);
                    return Ok(());
                }
                Transition::Rust(next) => action = next,
                Transition::Published => return Ok(()),
            }
        }
    }

    fn publish_action(&mut self, step: &mut Step, slots: Vec<SlotId>) -> Result<Transition, Fault> {
        let scheduled = self.scheduled()?;
        scheduled.publishing = slots;
        if scheduled.around.is_some() {
            return Ok(Transition::Host(Effect::ContinueAround {
                id: self.next_id()?,
                actions: Vec::new(),
            }));
        }
        let slots = scheduled.started.clone();
        if slots.is_empty() {
            let Some(next) = self.settle_tools(step, vec![])? else {
                return Ok(Transition::Published);
            };
            return Ok(Transition::Rust(next));
        }
        Ok(Transition::Host(Effect::SettleTools {
            id: self.next_id()?,
            slots,
        }))
    }

    fn finish_action(&mut self, step: &mut Step) -> Result<(), Fault> {
        let scheduled = self.scheduled()?;
        let conclusion = scheduled.conclusion.take();
        let calls = std::mem::take(&mut scheduled.observed);
        let warnings = std::mem::take(&mut scheduled.advice);
        let mut guard = std::mem::take(&mut scheduled.guard);
        let cycle = guard.warning.take();
        let can_replan =
            self.config.tool_budget_policy != super::step_budget::ToolBudgetPolicy::Stop && !self.step_budget_spent();
        let stop = self.loop_guard.after(guard, can_replan);
        self.set_guard_stop(stop);
        self.finish_deep_batch();
        for warning in warnings.into_iter().chain(cycle) {
            self.append_advice(step, warning.producer, &warning.message);
        }
        if calls.is_empty() {
            return self.finish_tool_batch(step, conclusion);
        }
        self.phase = Phase::AfterToolBatch(conclusion);
        step.effects.push(Effect::AfterToolBatch {
            id: self.next_id()?,
            hook: self.issue_result_wave(None),
            invoke: self.config.hooks.after_tool_batch,
            calls,
        });
        Ok(())
    }

    fn prepare_action(&mut self, step: &mut Step, slot: SlotId, call: ToolCall) -> Result<Transition, Fault> {
        announce_tool(step, &call, self.config.emit_events);
        let tool = self.tool_catalog.get(&call.tool_name).copied().filter(|tool| {
            !self.undisclosed_team_controls || tool.control.is_none_or(crate::team::managed_catalog::Tool::initial)
        });
        let checkpoint = self.config.hooks.checkpoint;
        let policies = self.lifecycle.is_some() || !self.config.tool_policy.is_empty() || self.config.approval_broker;
        let declined = match self.confirmation_decline(&call.tool_name)? {
            Some(result) => Some(result),
            None => self.guard_or_tool_budget(slot, &call, tool)?,
        };
        let prepare = self.config.max_tool_calls.is_some();
        let duration = self.config.max_tool_duration;
        let exclusive = !checkpoint && !policies && !prepare && tool.is_some_and(|t| !t.budget_exempt);
        let scheduled = self.scheduled()?;
        if let Some(result) = declined {
            return scheduled.decline(slot, call, result);
        }
        if tool.is_some_and(|tool| tool.local) {
            scheduled.calls.insert(slot, call);
            return Ok(Transition::Rust(scheduled.queue.prepared(slot, Preparation::Local)?));
        }
        let Some(super::catalog::Registration {
            id: tool,
            classify,
            awaits_person,
            timeout,
            ..
        }) = tool
        else {
            return scheduled.unknown_tool(slot, call);
        };
        let duration = duration.filter(|_| !awaits_person);
        let (timeout, pipeline) = scheduled.set_deadline(slot, (timeout, duration), checkpoint || policies);
        if !classify && !checkpoint && !policies && !prepare && timeout.is_none() {
            scheduled.calls.insert(slot, call);
            return Ok(Transition::Rust(
                scheduled.queue.prepared(slot, Preparation::Exclusive { tool })?,
            ));
        }
        scheduled.calls.insert(slot, call.clone());
        let eligible = scheduled.single && exclusive && timeout.is_none() && pipeline.is_none();
        let id = self.next_id()?;
        let exclusive_program = eligible
            && self.owned_signal
            && self.message_seed.is_some()
            && self.work_clock.is_none()
            && !self.observes_tool_results()
            && self.programs.as_ref().is_some_and(|p| p.registered(&call.tool_name));
        Ok(Transition::Host(Effect::PrepareTool {
            exclusive_program,
            pipeline,
            id,
            slot,
            tool,
            call,
            turn: self.config.turn,
            step: self.steps,
        }))
    }

    fn finish_tool_batch(&mut self, step: &mut Step, conclusion: Option<String>) -> Result<(), Fault> {
        self.emit_step_end(step);
        if let Some(tool_name) = conclusion {
            self.consider_terminal(step, Reason::ConcludedByTool { tool_name })
        } else {
            self.continue_after_tool_budget(step)
        }
    }

    pub(super) fn after_tool_hook(
        &mut self,
        step: &mut Step,
        hook: Option<super::lifecycle_hooks::dispatch::Reply>,
    ) -> Result<(), Fault> {
        if !self.accept_batch_wave(step, hook)? {
            return Ok(());
        }
        let Phase::AfterToolBatch(conclusion) = &mut self.phase else {
            return Err(Fault::CompletionKind);
        };
        let conclusion = conclusion.take();
        self.finish_tool_batch(step, conclusion)
    }
}
