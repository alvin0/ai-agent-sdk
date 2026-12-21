//! Settle Rust-owned effects before exposing an interrupted run.
use super::{AgentRun, Fault, Phase, Reason, Step, report};

impl AgentRun {
    pub fn abort(&mut self) -> Result<Step, Fault> {
        self.abort_started_model(false)
    }

    pub(super) fn abort_before_model_dispatch(&mut self) -> Result<Step, Fault> {
        if !matches!(self.phase, Phase::BeforeStep(_)) {
            return Err(Fault::CompletionKind);
        }
        let mut step = Step::default();
        self.record_hook(report::Status::Aborted);
        self.finish(&mut step, Reason::Aborted);
        Ok(self.publish(step))
    }

    pub(super) fn abort_started_model(&mut self, model_started: bool) -> Result<Step, Fault> {
        if matches!(self.phase, Phase::Finished) {
            return Err(Fault::Finished);
        }
        let mut step = Step::default();
        self.record_hook(report::Status::Aborted);
        self.abort_clarification(&mut step);
        self.abort_tools(&mut step)?;
        self.retain_interrupted_model(&mut step, model_started)?;
        self.record_interruption(&mut step);
        if self.ending_turn() {
            self.finish(&mut step, Reason::Aborted);
        } else {
            self.consider_terminal(&mut step, Reason::Aborted)?;
        }
        Ok(self.publish(step))
    }
}
