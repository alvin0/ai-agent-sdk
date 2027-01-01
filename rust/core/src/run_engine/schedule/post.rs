//! Turn ordered tool receipts into public results and result policy effects.
use super::{AgentRun, BatchCall, Effect, Fault, ScheduledTools, SlotId, Step, ToolCall, announce_tool};
use crate::run_engine::{
    failure_span::BatchEnd,
    thrown::{Thrown, cancelled},
    tool_after::{Next as Post, PostBatch, ResultRow, Review, Stage},
    tool_result::spill::Record,
};

impl ScheduledTools {
    fn observe_result(&mut self, enabled: bool, call: &ToolCall, failed: bool) {
        if enabled {
            self.observed.push(BatchCall::of(call, failed));
        }
    }

    pub(super) fn post_rows(&mut self) -> Result<&mut PostBatch, Fault> {
        Ok(&mut self.post.as_mut().ok_or(Fault::CompletionKind)?.0)
    }
}

impl AgentRun {
    pub(super) fn continue_post_batch(&mut self, step: &mut Step, slot: SlotId, review: Review) -> Result<(), Fault> {
        let scheduled = self.scheduled()?;
        scheduled.pipeline.remove(&slot);
        let next = scheduled.post_rows()?.resume(slot, review)?;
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
                cut,
            } => {
                let hook = self.issue_result_wave(Some((&name, result.is_error)));
                if cut && policies.is_empty() {
                    let review = self.review_cut_result(Review::Stopped(String::new()));
                    return self.scheduled()?.post_rows()?.resume(slot, review).map(Some);
                }
                // The hooks of a cut call hear nothing. They count as cut off behind the callbacks.
                let hook = hook.filter(|_| !cut);
                step.effects.push(Effect::ToolAfter {
                    id: self.next_id()?,
                    hook,
                    slot,
                    args,
                    policies,
                    result,
                    cut,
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
            let stopped = cancelled().project(true)?;
            let scheduled = self.scheduled()?;
            let post = scheduled.post_rows()?;
            post.cut_pending(&stopped);
            post.forget_unheard();
            scheduled
                .failure
                .get_or_insert_with(|| BatchEnd::Host(thrown.ends_run(Some(&row.call.call_id))));
        }
        Ok(Post::Publish(row))
    }

    fn publish_post_row(
        &mut self,
        step: &mut Step,
        mut row: Box<ResultRow>,
        render: bool,
    ) -> Result<Option<Post>, Fault> {
        if render && row.stage == Stage::Unheard {
            announce_tool(step, &row.call, self.config.emit_events);
        }
        if render
            && self.config.custom_tool_errors
            && let Some(failure) = row.result.rendering_candidate().cloned()
        {
            self.scheduled()?.post_rows()?.store_rendering(row);
            step.effects.push(Effect::RenderToolError {
                id: self.next_id()?,
                failure,
            });
            return Ok(None);
        }
        if render && !self.config.legacy_tool_errors {
            row.result.accept_rendered_error(None);
        }
        if self.config.spill_tool_output
            && let Some(overflow) = self.plan_tool_output(&row.call.tool_name, &row.result)
        {
            let request = self.scheduled()?.post_rows()?.start_spill(row, overflow);
            step.effects.push(Effect::SpillToolOutput {
                id: self.next_id()?,
                request: Box::new(request),
            });
            return Ok(None);
        }
        self.publish_checked_tool(step, *row)?;
        Ok(Some(self.scheduled()?.post_rows()?.next()?))
    }

    pub(super) fn resume_tool_error_render(&mut self, step: &mut Step, text: Option<String>) -> Result<(), Fault> {
        let row = self.scheduled()?.post_rows()?.ready_rendered(text)?;
        match self.publish_post_row(step, row, false)? {
            Some(next) => self.post_actions(step, next),
            None => Ok(()),
        }
    }

    fn finish_post_batch(&mut self, step: &mut Step) -> Result<(), Fault> {
        let (_, action) = self.scheduled()?.post.take().ok_or(Fault::CompletionKind)?;
        match self.leave_results(step, action)? {
            Some(action) => self.issue_action(step, action),
            None => Ok(()),
        }
    }

    pub(super) fn resume_tool_spill(&mut self, step: &mut Step, record: Option<Record>) -> Result<(), Fault> {
        let row = self.scheduled()?.post_rows()?.finish_spill(record)?;
        self.publish_bounded_tool(step, *row)?;
        let next = self.scheduled()?.post_rows()?.next()?;
        self.post_actions(step, next)
    }

    pub(super) fn publish_checked_tool(&mut self, step: &mut Step, mut row: ResultRow) -> Result<(), Fault> {
        if let Some(overflow) = self.plan_tool_output(&row.call.tool_name, &row.result) {
            row.result = row.result.finish_output_overflow(overflow, None);
        }
        self.publish_bounded_tool(step, row)
    }

    fn publish_bounded_tool(&mut self, step: &mut Step, mut row: ResultRow) -> Result<(), Fault> {
        // A program runs alone, so the call that ended the turn belongs to it. No review sees this.
        let concluded = self.tool_conclusion.take();
        if let Some(name) = concluded {
            if !row.result.is_error {
                row.result.concludes_turn = Some(true);
            }
            self.scheduled()?.conclusion.get_or_insert(name);
        }
        self.complete_deep_tool((&row.call, row.admitted), &row.result);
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
