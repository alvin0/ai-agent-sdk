//! Translate the ordered tool scheduler into host effect batches.
mod cancelled;
mod group;
mod guards;
mod launch;
mod local;
mod order;
mod post;
mod preparation;
mod settle;
mod timing;
use super::{
    AgentRun, BatchCall, Completion, Effect, Fault, Pending, Phase, Reason, SlotId, Step, ToolCall, ToolOutcome,
    ToolPreparation,
    loop_guard::{Round, Warning},
    protocol::{ToolFailure, ToolSettlementOutcome},
    tool_after::PostBatch,
    tool_batch::{Action, Fault as BatchFault, HostValueId, Mode, Preparation, ToolBatch},
    tool_policy_driver::ToolPolicy,
    turn::announce_tool,
};
use std::collections::BTreeMap;

pub(super) struct ScheduledTools {
    single: bool,
    /// Another call can run beside the controls of the team, so the host runs them as well.
    beside: bool,
    queue: ToolBatch,
    refresh: Option<Box<Action>>,
    group: group::Group,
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
    post_args: BTreeMap<SlotId, HostValueId>,
    post: Option<(PostBatch, Action)>,
    /// The first error that ends the run behind this batch.
    failure: Option<super::failure_span::BatchEnd>,
    /// The caller aborted the run. The rest of the batch only ends.
    aborted: bool,
    pub(super) authorization: Option<(ToolPolicy, Mode)>,
    /// A call that nobody has heard of yet, because its mode decides when it starts.
    deferred: Option<order::Deferred>,
    /// The refusal of a call whose mode the host still decides.
    refused: Option<ToolOutcome>,
}

impl ScheduledTools {
    /// The call that waits for its permission.
    pub(super) fn waiting_call(&self) -> Option<String> {
        self.calls.get(&self.waiting_slot()?).map(|call| call.call_id.clone())
    }

    fn waiting_slot(&self) -> Option<SlotId> {
        self.authorization.as_ref().map(|(policy, _)| policy.slot())
    }

    pub(super) fn call_named(&self, id: &str) -> Option<&ToolCall> {
        self.calls.values().find(|call| call.call_id == id)
    }

    /// Whether a callback hears of a cancelled call now.
    fn reviews_cut(&self) -> bool {
        self.post.as_ref().is_some_and(|(post, _)| post.reviews_cut())
    }

    fn decline(&mut self, slot: SlotId, mode: Mode, result: ToolOutcome) -> Result<Action, Fault> {
        self.ready_results.insert(slot, result.into());
        Ok(self.queue.prepared(slot, Preparation::Declined { mode })?)
    }

    fn fail(&mut self, slot: SlotId, mode: Mode, error: ToolFailure) -> Result<Action, Fault> {
        let result = ToolOutcome {
            error: Some(error),
            ..ToolOutcome::default()
        };
        self.decline(slot, mode, result)
    }
}

enum Transition {
    Host(Box<Effect>),
    Rust(Action),
    Published,
}

impl Transition {
    fn host(effect: Effect) -> Self {
        Self::Host(Box::new(effect))
    }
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
        self.begin_deep_batch(&calls);
        let guard = self.guard_batch(&calls);
        let single = calls.len() == 1;
        let beside = !single && self.runs_beside_controls(&calls);
        let mut queue = ToolBatch::new(calls, limit)?;
        let action = queue.next()?;
        self.phase = Phase::ScheduledTools(Box::new(ScheduledTools {
            single,
            beside,
            queue,
            refresh: None,
            group: group::Group::default(),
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
            post_args: BTreeMap::new(),
            post: None,
            failure: None,
            aborted: false,
            authorization: None,
            deferred: None,
            refused: None,
        }));
        self.issue_action(step, action)
    }

    pub(super) fn continue_tools(&mut self, step: &mut Step, completions: Vec<Completion>) -> Result<(), Fault> {
        let reply = completions.into_iter().next().ok_or(Fault::CompletionCount)?;
        if let Completion::ModelCatalogCaptured { id, snapshot } = reply {
            let action = self.scheduled()?.refresh.take().ok_or(Fault::CompletionOrder)?;
            self.refresh_dispatch(id, snapshot)?;
            return self.issue_action(step, *action);
        }
        if let Completion::ToolDeadline { unheard, .. } = reply {
            return self.continue_pipeline_timeout(step, unheard);
        }
        self.complete_tool_effect(step, reply)
    }

    fn complete_tool_effect(&mut self, step: &mut Step, reply: Completion) -> Result<(), Fault> {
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
                let review = if self.scheduled()?.reviews_cut() {
                    self.review_cut_result(review)
                } else {
                    self.merge_review(step, review, hook)?
                };
                return self.continue_post_batch(step, slot, review);
            }
            ([Pending::UserInput(_, slot)], Completion::UserInputOpened { .. }) => {
                return self.announce_question(step, *slot);
            }
            ([Pending::UserInputWait(_, slot)], Completion::UserInputSettled { answer, .. }) => {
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
            ([Pending::SettleTools(..)], Completion::ToolsSettled { results, .. }) => {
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
        outcome: Result<(HostValueId, Mode), (ToolFailure, Mode)>,
    ) -> Result<(), Fault> {
        let scheduled = self.scheduled()?;
        let action = match outcome {
            Ok((args, mode)) => scheduled.queue.prepared(slot, Preparation::Allowed { args, mode })?,
            Err((error, mode)) => scheduled.fail(slot, mode, error)?,
        };
        self.issue_action(step, action)
    }

    fn issue_action(&mut self, step: &mut Step, mut action: Action) -> Result<(), Fault> {
        loop {
            let transition = match action {
                // No callback already launched or waiting on permission is rebound.
                Action::Prepare { .. } if self.refresh.dispatch => {
                    self.scheduled()?.refresh = Some(Box::new(action));
                    step.effects.push(Effect::CaptureModelCatalog {
                        id: self.next_id()?,
                        context_only: false,
                        pair_if_empty: false,
                        disable_choice: false,
                        dispatch: None,
                    });
                    return Ok(());
                }
                Action::Prepare { .. } if !self.ledger.start_tools(1) => {
                    // The refused call leaves concurrent operations without terminal records.
                    self.ledger.unmatched_tools = Some(self.scheduled()?.started.len());
                    return Ok(());
                }
                Action::Prepare { slot, call } => self.prepare_action(step, slot, call)?,
                Action::Resume { slot } => self.resume_action(step, slot)?,
                Action::Start { slot, args } => Transition::host(self.start_tool(slot, args)?),
                Action::Execute { slot, tool } => {
                    let call = self
                        .scheduled()?
                        .calls
                        .get(&slot)
                        .cloned()
                        .ok_or(Fault::CompletionOrder)?;
                    Transition::host(Effect::ExecuteTool {
                        id: self.next_id()?,
                        slot,
                        tool,
                        call,
                        step: self.steps,
                        turn: self.config.turn,
                    })
                }
                Action::Local { slot } => self.complete_local_tool(slot)?,
                Action::Publish { slots } => self.publish_action(step, slots)?,
                Action::Finished => return self.finish_action(step),
            };
            match transition {
                Transition::Host(effect) => {
                    step.effects.push(*effect);
                    return Ok(());
                }
                Transition::Rust(next) => action = next,
                Transition::Published => return Ok(()),
            }
        }
    }

    fn publish_action(&mut self, step: &mut Step, slots: Vec<SlotId>) -> Result<Transition, Fault> {
        let scheduled = self.scheduled()?;
        // A result that no body has to deliver goes out at once.
        let ready = slots
            .first()
            .is_some_and(|slot| scheduled.ready_results.contains_key(slot));
        scheduled.publishing = slots;
        let slots = scheduled.started.clone();
        let cut = scheduled.failure.is_some();
        if slots.is_empty() || ready {
            let Some(next) = self.settle_tools(step, vec![])? else {
                return Ok(Transition::Published);
            };
            return Ok(Transition::Rust(next));
        }
        Ok(Transition::host(Effect::SettleTools {
            id: self.next_id()?,
            slots,
            cut,
        }))
    }

    /// Lifecycle hooks count a batch hook that has nobody to call. Returns whether one of them
    /// has stopped the run.
    pub(in crate::run_engine) fn imply_batch_hook(&mut self, step: &mut Step) -> bool {
        if self.lifecycle.is_none() {
            return false;
        }
        self.imply_hook(super::observation::hooks::Hook::AfterToolBatch);
        self.end_stopped_batch(step)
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
        self.tool_budget_notice(step);
        self.budget.warnings = warnings.into_iter().chain(cycle).collect();
        if calls.is_empty() {
            return self.leave_quiet_batch(step, conclusion);
        }
        self.leave_batch(step, conclusion, calls)
    }

    pub(super) fn finish_tool_batch(&mut self, step: &mut Step, conclusion: Option<String>) -> Result<(), Fault> {
        self.close_tool_step(step);
        if self.programs.as_ref().is_some_and(|runtime| runtime.standalone) {
            self.finish(step, Reason::Completed);
            return Ok(());
        }
        if let Some(tool_name) = conclusion {
            self.consider_terminal(step, Reason::ConcludedByTool { tool_name })
        } else {
            self.continue_after_tool_budget(step)
        }
    }

    /// The warnings look back at the whole step.
    pub(super) fn close_tool_step(&mut self, step: &mut Step) {
        self.emit_step_end(step);
        self.budget.used_tools = true;
        for warning in std::mem::take(&mut self.budget.warnings) {
            self.append_advice(step, warning.producer, &warning.message);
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
        self.leave_tools(step, conclusion)
    }
}
