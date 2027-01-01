//! Take the results of started calls in model order. The first ones are published while slower
//! calls go on.
use super::{Action, AgentRun, Fault, ScheduledTools, SlotId, Step, ToolCall, ToolOutcome};
use crate::run_engine::{
    ModelFailure, ToolSettlement,
    authorization::PolicyId,
    failure_span::BatchEnd,
    protocol::ToolSettlementOutcome,
    thrown::{self, cancelled},
    tool_after::{PostBatch, ResultRow, Stage},
};
use std::collections::BTreeMap;

struct SettledTool {
    slot: SlotId,
    call: ToolCall,
    result: ToolOutcome,
    stage: Stage,
}

struct SettledBatch {
    action: Action,
    tools: Vec<SettledTool>,
}

impl ScheduledTools {
    fn consume_settlements(&mut self, results: Vec<ToolSettlement>, reviews: bool) -> Result<SettledBatch, Fault> {
        let settled = self.started.iter().take(results.len()).copied();
        if !results.iter().map(|result| result.slot).eq(settled) {
            return Err(Fault::CompletionOrder);
        }
        self.started.drain(..results.len());
        let completed = results.into_iter().map(|result| (result.slot, result.outcome));
        let mut completed = completed.collect::<BTreeMap<_, _>>();
        let mut tools = Vec::with_capacity(self.publishing.len());
        let mut slots = Vec::with_capacity(self.publishing.len());
        for slot in std::mem::take(&mut self.publishing) {
            let Some(result) = completed.remove(&slot).or_else(|| self.ready_results.remove(&slot)) else {
                break;
            };
            let call = self.calls.remove(&slot).ok_or(Fault::CompletionOrder)?;
            let reviewed = reviews && self.post_args.contains_key(&slot);
            let result = if reviewed { result } else { result.unreviewed() };
            let (result, stage) = self.settled_result((slot, &call), result)?;
            slots.push(slot);
            tools.push(SettledTool {
                slot,
                call,
                result,
                stage,
            });
        }
        if slots.is_empty() || !completed.is_empty() {
            return Err(Fault::CompletionOrder);
        }
        let action = self.queue.published(&slots)?;
        Ok(SettledBatch { action, tools })
    }

    fn settled_result(
        &mut self,
        (slot, call): (SlotId, &ToolCall),
        result: ToolSettlementOutcome,
    ) -> Result<(ToolOutcome, Stage), Fault> {
        let deadline = self.deadlines.remove(&slot);
        if matches!(result, ToolSettlementOutcome::PipelineTimedOut) {
            return Ok((self.expired_pipeline(slot)?, Stage::Cut));
        }
        if self.failure.is_some() {
            // An earlier call ended the run. Its siblings were told to stop.
            return Ok((cancelled(), Stage::Cut));
        }
        let result = match result {
            ToolSettlementOutcome::Result { result } => *result,
            ToolSettlementOutcome::TimedOut { meta, unshared } => {
                deadline.ok_or(Fault::CompletionKind)?.expired(meta, unshared)
            }
            ToolSettlementOutcome::Fault(thrown) => {
                self.post_args.remove(&slot);
                let result = thrown.outcome();
                let ends = thrown.is_fatal();
                self.failure = ends.then(|| BatchEnd::Host(thrown.ends_run(Some(&call.call_id))));
                result
            }
            ToolSettlementOutcome::Stopped(message) => {
                self.post_args.remove(&slot);
                self.failure = Some(BatchEnd::Stopped(message.clone()));
                thrown::failed(ModelFailure::HOOK_STOP, message)
            }
            ToolSettlementOutcome::PipelineTimedOut | ToolSettlementOutcome::Returned { .. } => {
                return Err(Fault::CompletionKind);
            }
        };
        Ok((result, if self.aborted { Stage::Cut } else { Stage::Open }))
    }

    fn expired_pipeline(&mut self, slot: SlotId) -> Result<ToolOutcome, Fault> {
        if !self.pipeline.remove(&slot) {
            return Err(Fault::CompletionKind);
        }
        Ok(crate::run_engine::tool_deadline::ToolDeadline::pipeline_outcome(true))
    }
}

impl AgentRun {
    pub(super) fn settle_tools(
        &mut self,
        step: &mut Step,
        mut results: Vec<ToolSettlement>,
    ) -> Result<Option<Action>, Fault> {
        for settled in &mut results {
            let outcome = std::mem::replace(
                &mut settled.outcome,
                ToolSettlementOutcome::TimedOut {
                    meta: None,
                    unshared: None,
                },
            );
            settled.outcome = outcome.accept(false)?;
        }
        if !self.finish_program_tools(&mut results)? || !self.answer_controls(step, &mut results)? {
            return Ok(None);
        }
        self.settle_answers(step, results)
    }

    pub(super) fn settle_answers(
        &mut self,
        step: &mut Step,
        results: Vec<ToolSettlement>,
    ) -> Result<Option<Action>, Fault> {
        let policies = self.review_policies();
        let review_results = !policies.is_empty() || self.observes_tool_results();
        let needs_publication = self.config.spill_tool_output || self.config.custom_tool_errors;
        let scheduled = self.scheduled()?;
        let batch = scheduled.consume_settlements(results, review_results)?;
        let mut reviewed = false;
        for tool in &batch.tools {
            if review_results && scheduled.post_args.contains_key(&tool.slot) {
                reviewed = true;
            } else if scheduled.pipeline.remove(&tool.slot) {
                step.retire_tool_timers.push(tool.slot);
            }
        }
        if needs_publication || reviewed {
            self.start_post_batch(step, batch, policies)?;
            return Ok(None);
        }
        for SettledTool { call, result, .. } in batch.tools {
            let row = ResultRow {
                call,
                control: false,
                admitted: result.admitted,
                budget_declined: result.budget_declined,
                result: result.project(self.config.legacy_tool_errors)?,
                capability: None,
                unshared: None,
                stage: Stage::Open,
            };
            self.publish_checked_tool(step, row)?;
        }
        self.leave_results(step, batch.action)
    }

    /// The callbacks of the application that review a result.
    pub(super) fn review_policies(&self) -> Vec<PolicyId> {
        let policies = self.config.tool_policy.iter().filter(|callback| callback.after);
        policies.map(|callback| callback.id).collect()
    }

    fn start_post_batch(&mut self, step: &mut Step, batch: SettledBatch, policies: Vec<PolicyId>) -> Result<(), Fault> {
        let legacy_errors = self.config.legacy_tool_errors || self.config.custom_tool_errors;
        let catalog = std::sync::Arc::clone(&self.tool_catalog);
        let scheduled = self.scheduled()?;
        let mut rows = Vec::with_capacity(batch.tools.len());
        for tool in batch.tools {
            let SettledTool {
                slot,
                call,
                stage,
                mut result,
            } = tool;
            let args = scheduled.post_args.remove(&slot);
            let capability = args.map(|args| (slot, args));
            // A callback reads the plain message. The text for the model comes after it.
            let plain = legacy_errors || capability.is_some();
            rows.push(ResultRow {
                control: catalog.get(&call.tool_name).is_some_and(|tool| tool.local),
                call,
                admitted: result.admitted,
                budget_declined: result.budget_declined,
                unshared: result.unshared.take(),
                result: result.project(plain)?,
                capability,
                stage,
            });
        }
        self.review_rows(step, PostBatch::new(rows, policies), batch.action)
    }

    pub(super) fn review_rows(&mut self, step: &mut Step, mut post: PostBatch, action: Action) -> Result<(), Fault> {
        let next = post.next()?;
        self.scheduled()?.post = Some((post, action));
        self.post_actions(step, next)
    }

    /// Go on behind published results. A fatal error first stops the calls that still run.
    pub(super) fn leave_results(&mut self, step: &mut Step, action: Action) -> Result<Option<Action>, Fault> {
        if matches!(action, Action::Publish { .. }) {
            return Ok(Some(action));
        }
        let scheduled = self.scheduled()?;
        let aborted = scheduled.aborted;
        if let Some(end) = scheduled.failure.take() {
            self.end_failed_batch(step, end, aborted);
            return Ok(None);
        }
        if aborted && matches!(action, Action::Finished) {
            let calls = std::mem::take(&mut scheduled.observed);
            self.end_aborted_tools(step, calls)?;
            return Ok(None);
        }
        Ok(Some(action))
    }
}
