//! Settle Rust-owned effects before exposing an interrupted run.
use super::{AgentRun, Fault, Phase, Reason, Step, report};

impl AgentRun {
    pub fn abort(&mut self) -> Result<Step, Fault> {
        self.abort_started_model(Step::default(), (false, true))
    }

    pub(super) fn abort_before_model_dispatch(&mut self) -> Result<Step, Fault> {
        if !matches!(self.phase, Phase::BeforeStep(_)) {
            return Err(Fault::CompletionKind);
        }
        let mut step = Step::default();
        self.record_hook(report::Status::Aborted, None);
        step.cut_off_hook = true;
        self.abort_hook(&mut step);
        Ok(self.publish(step))
    }

    // Only the turn opening can stop between setup and the first request.
    pub(super) fn settle_opening(&mut self, performed: bool) {
        if performed && self.steps == 1 && matches!(self.phase, Phase::BeforeStep(_)) {
            self.record_hook(report::Status::Success, None);
            self.pending.clear();
            self.phase = Phase::Ready;
        }
    }

    /// The next request gets no note about an interruption, and no other hook hears about this end.
    pub(super) fn abort_hook(&mut self, step: &mut Step) {
        self.finish(step, Reason::Aborted);
        if let Some(outcome) = &mut step.done {
            outcome.hook_aborted = true;
        }
    }

    /// The host tells whether a model call had started, and whether it had performed its effects.
    pub(super) fn abort_started_model(
        &mut self,
        mut step: Step,
        (model_started, performed): (bool, bool),
    ) -> Result<Step, Fault> {
        if matches!(self.phase, Phase::Finished) {
            return Err(Fault::Finished);
        }
        self.place_pending_tool(performed);
        self.deliver_activations(&mut step);
        self.deliver_child_hooks(&mut step)?;
        let counted = self.tallies.hooks.aborted();
        let in_hook = self.awaits_hook();
        if performed || !self.awaiting_retry() {
            self.record_hook(report::Status::Aborted, None);
        }
        self.abort_maintenance_hook();
        let (in_lifecycle, around) = self.cut_off_lifecycle_hooks(&mut step);
        if step.done.is_some() {
            return Ok(self.publish(step));
        }
        step.cut_off_hook = around || self.tallies.hooks.aborted() > counted + in_lifecycle;
        let in_hook = in_hook || around;
        self.abort_clarification(&mut step, performed);
        if !self.abort_listening(&mut step)? {
            return Ok(self.publish(step));
        }
        if self.abort_tools(&mut step, performed)? {
            return Ok(self.publish(step));
        }
        self.retain_interrupted_model(&mut step, model_started)?;
        self.abort_retry(&mut step);
        if in_hook {
            self.abort_hook(&mut step);
        } else {
            self.consider_terminal(&mut step, Reason::Aborted)?;
        }
        Ok(self.publish(step))
    }
}
