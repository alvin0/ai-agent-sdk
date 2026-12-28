//! Finish the run after publishing the pending terminal facts.
use super::{AgentRun, ModelFailure, Outcome, Phase, Reason, Step};

impl AgentRun {
    pub(super) fn finish(&mut self, step: &mut Step, reason: Reason) {
        if let Some(maintenance) = &mut self.maintenance {
            maintenance.cancel();
        }

        let waiting = self.waiting_call(&reason);
        self.close_pending_approval(step, matches!(reason, Reason::Aborted));
        self.project_injected(step);
        self.notify_terminal(&reason, step.host_failure.as_ref());
        self.phase = Phase::Finished;
        self.pending.clear();
        if let Some(cut) = self.programs.as_mut().and_then(|programs| programs.close()) {
            self.tool_calls = self.tool_calls.saturating_add(cut.charged);
            self.left_child = cut.open;
        }
        let left = self.left_child.take().inspect(|_| {
            // Nothing says how a child ends that ignores the end of its program.
            self.tallies.tools.record(super::report::Status::Unknown);
        });
        let text = std::mem::take(&mut self.text);
        let mut outcome = self.outcome(reason, text);
        outcome.open_tool = waiting.or(left);
        step.done = Some(outcome);
        self.ledger.end_turn();
    }

    /// The call whose permission the run waits for when an error of a callback ends it. Nothing
    /// says how such a call ends, and the next request closes it.
    fn waiting_call(&mut self, reason: &Reason) -> Option<String> {
        let thrown = match reason {
            Reason::HostFailure { .. } => true,
            Reason::Error { failure } => failure.code == ModelFailure::HOOK_STOP,
            _ => false,
        };
        let Phase::ScheduledTools(tools) = &self.phase else {
            return None;
        };
        let call = tools.waiting_call().filter(|_| thrown)?;
        self.tallies.tools.record(super::report::Status::Unknown);
        self.history_needs_pairing = true;
        Some(call)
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
            .check_size(self.tallies.hooks.total() + self.tallies.memory.total());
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
            hook_aborted: false,
            broke_off: None,
            open_tool: None,
            ended_turn: false,
        }
    }
}
