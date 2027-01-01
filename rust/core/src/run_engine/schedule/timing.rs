//! Match a host timer expiry to the current slot and operation.
use super::{AgentRun, Fault, Pending, ScheduledTools, SlotId, Step};
use crate::run_engine::tool_after::Review;
use crate::run_engine::tool_deadline::{BodyDeadline, PipelineDeadline, ToolDeadline};

impl ScheduledTools {
    pub(super) fn set_deadline(
        &mut self,
        slot: SlotId,
        (body, duration): (Option<BodyDeadline>, Option<PipelineDeadline>),
        (staged, program): (bool, bool),
    ) -> (Option<ToolDeadline>, Option<ToolDeadline>) {
        let pipeline = duration
            .filter(|_| staged)
            .map(|d| ToolDeadline::pipeline(d).for_call(program));
        if pipeline.is_some() {
            self.pipeline.insert(slot);
        }
        let timeout = ToolDeadline::earlier(body, duration.filter(|_| pipeline.is_none())).map(|d| d.for_call(program));
        if let Some(timeout) = timeout {
            self.deadlines.insert(slot, timeout);
        }
        (timeout, pipeline)
    }
}

impl AgentRun {
    pub(super) fn continue_pipeline_timeout(&mut self, step: &mut Step, unheard: bool) -> Result<(), Fault> {
        enum Phase {
            Policy,
            Checkpoint,
            Review,
        }
        let (slot, phase) = match self.pending.as_slice() {
            [Pending::ToolPolicy(_, slot)] => (*slot, Phase::Policy),
            [Pending::CheckpointTool(_, slot)] => (*slot, Phase::Checkpoint),
            [Pending::ToolAfter(_, slot)] => (*slot, Phase::Review),
            _ => return Err(Fault::CompletionKind),
        };
        let scheduled = self.scheduled()?;
        if !scheduled.pipeline.remove(&slot) {
            return Err(Fault::CompletionKind);
        }
        match phase {
            Phase::Policy => {
                let (_, mode) = scheduled.authorization.take().ok_or(Fault::CompletionKind)?;
                self.close_pending_approval(step, false);
                self.apply_authorization(step, slot, Err((ToolDeadline::pipeline_error(), mode)))
            }
            Phase::Checkpoint => {
                let (expected, _) = scheduled.checkpoint.take().ok_or(Fault::CompletionKind)?;
                if expected != slot {
                    return Err(Fault::CompletionOrder);
                }
                scheduled
                    .ready_results
                    .insert(slot, ToolDeadline::pipeline_outcome(false).into());
                let next = scheduled.queue.started(slot)?;
                self.issue_action(step, next)
            }
            Phase::Review => {
                let result = ToolDeadline::pipeline_outcome(true).project(true)?;
                let next = if unheard {
                    self.forget_result_wave();
                    self.scheduled()?.post_rows()?.cut_late(slot, result)?
                } else {
                    self.review_cut_result(Review::Stopped(String::new()));
                    self.scheduled()?.post_rows()?.timed_out(slot, result)?
                };
                self.post_actions(step, next)
            }
        }
    }
}
