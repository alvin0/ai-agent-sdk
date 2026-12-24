//! Turn ordered tool receipts into public results and result policy effects.
use super::{Action, AgentRun, BatchCall, Effect, Fault, ScheduledTools, SlotId, Step, ToolCall, ToolOutcome};
use crate::run_engine::{
    ToolSettlement,
    failure_span::HostFailure,
    protocol::ToolSettlementOutcome,
    thrown::{Thrown, cancelled},
    tool_after::{Next as Post, PostBatch, ResultRow, Review},
    tool_result::spill::Record,
};
use std::collections::BTreeMap;

struct SettledTool {
    slot: SlotId,
    call: ToolCall,
    result: ToolOutcome,
}

struct SettledBatch {
    action: Action,
    tools: Vec<SettledTool>,
    failure: Option<HostFailure>,
}

impl ScheduledTools {
    fn consume_settlements(&mut self, results: Vec<ToolSettlement>, reviews: bool) -> Result<SettledBatch, Fault> {
        if results
            .iter()
            .map(|result| result.slot)
            .ne(self.started.iter().copied())
        {
            return Err(Fault::CompletionOrder);
        }
        let slots = std::mem::take(&mut self.publishing);
        let action = self.queue.published(&slots)?;
        self.started.clear();
        let mut completed = results
            .into_iter()
            .map(|result| (result.slot, result.outcome))
            .collect::<BTreeMap<_, _>>();
        let mut failure = None;
        let mut tools = Vec::with_capacity(slots.len());
        for slot in slots {
            let call = self.calls.remove(&slot).ok_or(Fault::CompletionOrder)?;
            let result = completed
                .remove(&slot)
                .or_else(|| self.ready_results.remove(&slot))
                .ok_or(Fault::CompletionOrder)?;
            let result = if reviews && self.post_args.contains_key(&slot) {
                result
            } else {
                result.unreviewed()
            };
            let deadline = self.deadlines.remove(&slot);
            let result = match result {
                _ if failure.is_some() => {
                    // An earlier call ended the run. Its siblings were told to stop.
                    self.post_args.remove(&slot);
                    cancelled()
                }
                ToolSettlementOutcome::Result { result } => *result,
                ToolSettlementOutcome::TimedOut => deadline.ok_or(Fault::CompletionKind)?.result(),
                ToolSettlementOutcome::PipelineTimedOut => self.expired_pipeline(slot)?,
                ToolSettlementOutcome::Fault(thrown) => {
                    self.post_args.remove(&slot);
                    let result = thrown.outcome();
                    failure = thrown.is_fatal().then(|| thrown.ends_run(Some(&call.call_id)));
                    result
                }
            };
            tools.push(SettledTool { slot, call, result });
        }
        Ok(SettledBatch { action, tools, failure })
    }

    fn expired_pipeline(&mut self, slot: SlotId) -> Result<ToolOutcome, Fault> {
        if !self.pipeline.remove(&slot) {
            return Err(Fault::CompletionKind);
        }
        self.post_args.remove(&slot);
        Ok(crate::run_engine::tool_deadline::ToolDeadline::pipeline_outcome(true))
    }

    fn observe_result(&mut self, enabled: bool, call: &ToolCall, failed: bool) {
        if enabled {
            self.observed.push(BatchCall {
                tool_name: call.tool_name.clone(),
                tool_call_id: call.call_id.clone(),
                is_error: failed,
            });
        }
    }
}

impl AgentRun {
    pub(super) fn settle_tools(
        &mut self,
        step: &mut Step,
        mut results: Vec<ToolSettlement>,
    ) -> Result<Option<Action>, Fault> {
        if !self.finish_program_tools(&mut results)? {
            return Ok(None);
        }
        let policies = self
            .config
            .tool_policy
            .iter()
            .filter(|callback| callback.after)
            .map(|callback| callback.id)
            .collect::<Vec<_>>();
        let review_results = !policies.is_empty() || self.observes_tool_results();
        let needs_publication = self.config.spill_tool_output || self.config.custom_tool_errors;
        let scheduled = self.scheduled()?;
        let batch = scheduled.consume_settlements(results, review_results)?;
        for tool in &batch.tools {
            if review_results && scheduled.post_args.contains_key(&tool.slot) {
                continue;
            }
            if scheduled.pipeline.remove(&tool.slot) {
                step.retire_tool_timers.push(tool.slot);
            }
        }
        if needs_publication
            || (review_results
                && batch
                    .tools
                    .iter()
                    .any(|tool| scheduled.post_args.contains_key(&tool.slot)))
        {
            self.start_post_batch(step, batch, policies)?;
            return Ok(None);
        }
        for SettledTool { call, result, .. } in batch.tools {
            let row = ResultRow {
                call,
                admitted: result.admitted,
                budget_declined: result.budget_declined,
                result: result.project(self.config.legacy_tool_errors)?,
                capability: None,
                unshared: None,
            };
            self.publish_checked_tool(step, row)?;
        }
        if let Some(failure) = batch.failure {
            self.fail_host(step, failure);
            return Ok(None);
        }
        Ok(Some(batch.action))
    }

    fn start_post_batch(
        &mut self,
        step: &mut Step,
        batch: SettledBatch,
        policies: Vec<crate::run_engine::authorization::PolicyId>,
    ) -> Result<(), Fault> {
        let legacy_errors = self.config.legacy_tool_errors;
        let scheduled = self.scheduled()?;
        let rows = batch
            .tools
            .into_iter()
            .map(|SettledTool { slot, call, mut result }| {
                let args = scheduled.post_args.remove(&slot);
                let capability = args.map(|args| (slot, args));
                Ok(ResultRow {
                    call,
                    admitted: result.admitted,
                    budget_declined: result.budget_declined,
                    unshared: result.unshared.take(),
                    result: result.project(legacy_errors)?,
                    capability,
                })
            })
            .collect::<Result<Vec<_>, Fault>>()?;
        let mut post = PostBatch::new(rows, policies);
        let next = post.next()?;
        scheduled.post = Some((post, batch.action, batch.failure));
        self.post_actions(step, next)
    }

    pub(super) fn continue_post_batch(&mut self, step: &mut Step, slot: SlotId, review: Review) -> Result<(), Fault> {
        self.scheduled()?.pipeline.remove(&slot);
        let (post, _, _) = self.scheduled()?.post.as_mut().ok_or(Fault::CompletionKind)?;
        let next = post.resume(slot, review)?;
        self.post_actions(step, next)
    }

    pub(super) fn post_actions(&mut self, step: &mut Step, mut next: Post) -> Result<(), Fault> {
        while let Some(action) = self.post_action(step, next)? {
            next = action;
        }
        Ok(())
    }

    fn post_action(&mut self, step: &mut Step, action: Post) -> Result<Option<Post>, Fault> {
        match action {
            Post::Publish(row) => self.publish_post_row(step, row, true),
            Post::Wait {
                name,
                slot,
                args,
                policies,
                result,
            } => {
                let hook = self.issue_result_wave(Some((&name, result.is_error)));
                step.effects.push(Effect::ToolAfter {
                    id: self.next_id()?,
                    hook,
                    slot,
                    args,
                    policies,
                    result,
                });
                Ok(None)
            }
            Post::Failed(row, thrown) => self.fail_review(row, thrown).map(Some),
            Post::Done => {
                self.finish_post_batch(step)?;
                Ok(None)
            }
        }
    }

    /// A review that throws replaces the result it was reading. A fatal error
    /// also stops the reviews that follow.
    fn fail_review(&mut self, mut row: Box<ResultRow>, thrown: Thrown) -> Result<Post, Fault> {
        let legacy_errors = self.config.legacy_tool_errors;
        row.result = thrown.result(legacy_errors)?;
        if thrown.is_fatal() {
            let stopped = cancelled().project(legacy_errors)?;
            let (post, _, failure) = self.scheduled()?.post.as_mut().ok_or(Fault::CompletionKind)?;
            post.replace_pending(&stopped);
            *failure = Some(thrown.ends_run(Some(&row.call.call_id)));
        }
        Ok(Post::Publish(row))
    }

    fn publish_post_row(&mut self, step: &mut Step, row: Box<ResultRow>, render: bool) -> Result<Option<Post>, Fault> {
        if render
            && self.config.custom_tool_errors
            && let Some(failure) = row.result.rendering_candidate().cloned()
        {
            self.scheduled()?
                .post
                .as_mut()
                .ok_or(Fault::CompletionKind)?
                .0
                .store_rendering(row);
            step.effects.push(Effect::RenderToolError {
                id: self.next_id()?,
                failure,
            });
            return Ok(None);
        }
        if self.config.spill_tool_output
            && let Some(overflow) = self.plan_tool_output(&row.call.tool_name, &row.result)
        {
            let post = &mut self.scheduled()?.post.as_mut().ok_or(Fault::CompletionKind)?.0;
            let request = post.start_spill(row, overflow);
            step.effects.push(Effect::SpillToolOutput {
                id: self.next_id()?,
                request: Box::new(request),
            });
            return Ok(None);
        }
        self.publish_checked_tool(step, *row)?;
        let (post, _, _) = self.scheduled()?.post.as_mut().ok_or(Fault::CompletionKind)?;
        Ok(Some(post.next()?))
    }

    pub(super) fn resume_tool_error_render(&mut self, step: &mut Step, text: Option<String>) -> Result<(), Fault> {
        let post = &mut self.scheduled()?.post.as_mut().ok_or(Fault::CompletionKind)?.0;
        let row = post.ready_rendered(text)?;
        match self.publish_post_row(step, row, false)? {
            Some(next) => self.post_actions(step, next),
            None => Ok(()),
        }
    }

    fn finish_post_batch(&mut self, step: &mut Step) -> Result<(), Fault> {
        let (_, action, failure) = self.scheduled()?.post.take().ok_or(Fault::CompletionKind)?;
        if let Some(failure) = failure {
            self.fail_host(step, failure);
            return Ok(());
        }
        self.issue_action(step, action)
    }

    pub(super) fn resume_tool_spill(&mut self, step: &mut Step, record: Option<Record>) -> Result<(), Fault> {
        let row = self
            .scheduled()?
            .post
            .as_mut()
            .ok_or(Fault::CompletionKind)?
            .0
            .finish_spill(record)?;
        self.publish_bounded_tool(step, *row)?;
        let next = self.scheduled()?.post.as_mut().ok_or(Fault::CompletionKind)?.0.next()?;
        self.post_actions(step, next)
    }

    fn publish_checked_tool(&mut self, step: &mut Step, mut row: ResultRow) -> Result<(), Fault> {
        if let Some(overflow) = self.plan_tool_output(&row.call.tool_name, &row.result) {
            row.result = row.result.finish_output_overflow(overflow, None);
        }
        self.publish_bounded_tool(step, row)
    }

    fn publish_bounded_tool(&mut self, step: &mut Step, mut row: ResultRow) -> Result<(), Fault> {
        self.complete_deep_tool(&row.call, row.admitted);
        row.result = row.result.bound_retention(self.config.max_tool_result_bytes)?;
        let after_tool_batch = self.config.hooks.after_tool_batch || self.observes_tool_batch();
        let key = crate::run_engine::loop_guard::Key::new(row.call.tool_name.clone(), &row.call.raw_arguments);
        let tool = self
            .tool_catalog
            .get(&row.call.tool_name)
            .filter(|tool| !tool.budget_exempt)
            .map(|tool| tool.id);
        self.loop_guard.remember(&row.call, tool, &row.result);
        let warnings = self.loop_guard.record(key, row.result.is_error);
        let scheduled = self.scheduled()?;
        let declined = row.budget_declined
            || row
                .result
                .meta
                .as_ref()
                .is_some_and(|meta| meta.get("declined").and_then(serde_json::Value::as_bool) == Some(true));
        scheduled.guard.observe(row.admitted, declined, row.result.is_error);
        scheduled.advice.extend(warnings);
        scheduled.observe_result(after_tool_batch, &row.call, row.result.is_error);
        if !row.result.is_error && row.result.concludes_turn == Some(true) {
            scheduled.conclusion.get_or_insert_with(|| row.call.tool_name.clone());
        }
        self.publish_tool_result(step, row.call, (row.result, (row.admitted, row.budget_declined)))
    }
}
