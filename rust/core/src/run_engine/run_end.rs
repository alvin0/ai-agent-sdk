//! Finish the run after publishing the pending terminal facts.
use super::{AgentRun, Outcome, Phase, Reason, Step};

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

    pub(super) fn outcome(&self, reason: Reason, text: super::text::Text) -> Outcome {
        let evidence = self.usage.finish();
        Outcome {
            reason,
            text,
            yielded: None,
            steps: self.steps,
            tool_calls: self.tool_calls,
            trace_id: self.config.trace_id.clone(),
            usage: evidence.authoritative.then(|| Box::new(evidence.reported.clone())),
            evidence,
        }
    }
}
