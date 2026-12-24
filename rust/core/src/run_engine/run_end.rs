//! Finish the run after publishing the pending terminal facts.
use super::{AgentRun, ModelFailure, Outcome, Phase, Reason, Step};

impl AgentRun {
    pub(super) fn finish(&mut self, step: &mut Step, reason: Reason) {
        if let Some(maintenance) = &mut self.maintenance {
            maintenance.cancel();
        }

        self.close_pending_approval(step, matches!(reason, Reason::Aborted));
        self.project_injected(step);
        self.notify_terminal(&reason);
        self.phase = Phase::Finished;
        self.pending.clear();
        if let Some(programs) = &mut self.programs {
            programs.close();
        }
        let text = std::mem::take(&mut self.text);
        step.done = Some(self.outcome(reason, text));
    }

    /// End a run that needs more than the caps of its ledger allow. Calls that
    /// this step started get no reply, so the next run closes them.
    pub(super) fn keep_caps(&mut self, step: &mut Step) -> bool {
        let over =
            |reason: &Reason| matches!(reason, Reason::Error { failure } if failure.code == ModelFailure::OVER_LEDGER);
        if step.done.as_ref().is_some_and(|done| over(&done.reason)) {
            return false;
        }
        self.ledger
            .check_size(self.hook_operations.total() + self.memory_operations.total());
        let Some(message) = self.ledger.take_refusal() else {
            return false;
        };
        self.history_needs_pairing = true;
        let failure = ModelFailure::over_ledger(message);
        step.effects.clear();
        self.finish(step, Reason::Error { failure });
        true
    }

    /// End a run after a step that exceeds a cap. Hooks hear only about a
    /// refused model call.
    pub(super) fn settle_caps(&mut self, step: &mut Step) {
        if self.keep_caps(step) {
            step.effects.clear();
        }
    }

    pub(super) fn outcome(&self, reason: Reason, text: super::text::Text) -> Outcome {
        let evidence = self.usage.finish();
        let reported = &evidence.reported;
        let exact = evidence.authoritative && reported.input_tokens.is_some() && reported.output_tokens.is_some();
        Outcome {
            reason,
            text,
            yielded: None,
            steps: self.steps,
            tool_calls: self.tool_calls,
            trace_id: self.config.trace_id.clone(),
            usage: exact.then(|| Box::new(evidence.reported.clone())),
            evidence,
        }
    }
}
