//! Hold a model request while the session performs context maintenance effects.
use super::{
    AgentRun, CompactionTrigger, Effect, FailureDiagnostic, Fault, Pending, Phase, Step,
    maintenance_rounds::{Next, Receipt},
    observation::record::Ended,
    protocol::ModelFailure,
    report::Status,
    request_retry::RetryRound,
};

pub(super) enum Continuation {
    BeforeStep,
    Overflow(Box<RetryRound>),
}

impl AgentRun {
    pub(super) fn maintain_pressure(&mut self, step: &mut Step) -> Result<bool, Fault> {
        if self.history.len() < 2 {
            return Ok(false);
        }
        let next = self
            .maintenance
            .as_mut()
            .map_or(Next::Dispatch, |state| state.pressure(self.config.turn));
        if let Next::Compact(trigger) = next {
            if !self.injected.consumer
                && let Some(state) = &mut self.maintenance
                && state.pressure_window.below(&self.history)
            {
                state.complete(Receipt::Skipped);
                self.project_injected(step);
                return Ok(false);
            }
            self.issue_maintenance(step, trigger, Continuation::BeforeStep)?;
            return Ok(true);
        }
        Ok(false)
    }

    pub(super) fn recover_overflow(&mut self, step: &mut Step, round: RetryRound) -> Result<(), Fault> {
        let next = self
            .maintenance
            .as_mut()
            .map_or(Next::Dispatch, |state| state.overflow(self.config.turn));
        match next {
            Next::Compact(trigger) => self.issue_maintenance(step, trigger, Continuation::Overflow(Box::new(round))),
            Next::Dispatch => self.dispatch_error_hook(step, round),
            Next::RetryRequest => Err(Fault::CompletionKind),
        }
    }

    fn issue_maintenance(
        &mut self,
        step: &mut Step,
        trigger: CompactionTrigger,
        goal: Continuation,
    ) -> Result<(), Fault> {
        let id = self.next_id()?;
        self.phase = Phase::Maintaining(goal);
        step.effects.push(Effect::Maintain { id, trigger });
        Ok(())
    }

    pub(super) fn maintenance_trigger(&self) -> Option<CompactionTrigger> {
        match self.pending.as_slice() {
            [Pending::Maintain(_, trigger)] => Some(*trigger),
            _ => None,
        }
    }

    /// Count the hook of the SDK that a compaction runs in. An observer has heard of its start.
    fn leave_maintenance(&mut self, status: Status, error: Option<serde_json::Value>) {
        self.tallies.hooks.record(status);
        self.told.maintained = Some(Ended { status, error });
    }

    /// The compaction runs inside a hook of the SDK. Its own end counts before the abort does.
    pub(super) fn abort_maintenance_hook(&mut self) {
        if !matches!(self.phase, Phase::Maintaining(_)) {
            return;
        }
        let error = self.told.cut_off.as_ref().map(FailureDiagnostic::data);
        self.leave_maintenance(Status::Aborted, error);
        let receipt = self.maintenance_receipt.take().unwrap_or(Receipt::Skipped);
        if let Some(state) = &mut self.maintenance {
            state.complete(receipt);
            state.cancel();
        }
    }

    pub(super) fn finish_maintenance(&mut self, step: &mut Step, failed: bool) -> Result<(), Fault> {
        let Phase::Maintaining(goal) = std::mem::replace(&mut self.phase, Phase::Ready) else {
            return Err(Fault::CompletionKind);
        };

        if let Some(message) = self.complete_compact_hooks(step)? {
            if matches!(goal, Continuation::BeforeStep) {
                self.tallies.memory.forget_last();
            }
            let failure = ModelFailure::local(ModelFailure::HOOK_STOP, message.clone());
            let error = FailureDiagnostic::stopped(&failure).data();
            self.leave_maintenance(Status::Error, Some(error));
            self.ledger.fail(Some(ModelFailure::HOOK_STOP));
            self.stop_from_hook(step, message);
            return Ok(());
        }
        if self.usage_required {
            return self.stop_for_usage(step);
        }
        if let Some(stop) = self.token_stop.take() {
            return self.stop_for_token_ceiling(step, stop);
        }
        let fallback = if failed { Receipt::Failed } else { Receipt::Skipped };
        let receipt = self.maintenance_receipt.take().unwrap_or(fallback);

        let next = self
            .maintenance
            .as_mut()
            .and_then(|state| state.complete(receipt))
            .ok_or(Fault::CompletionKind)?;
        match (next, goal) {
            (Next::Compact(trigger), goal) => self.issue_maintenance(step, trigger, goal),
            (Next::Dispatch, Continuation::BeforeStep) => {
                self.project_injected(step);
                self.begin_work_step(step)
            }
            (Next::Dispatch, Continuation::Overflow(round)) if self.config.hooks.on_request_error => {
                self.dispatch_error_hook(step, *round)
            }
            (Next::Dispatch, Continuation::Overflow(round)) => {
                if self.session_operations {
                    self.leave_maintenance(Status::Success, None);
                }
                self.fail_request(step, *round)
            }
            (Next::RetryRequest, Continuation::Overflow(round)) => {
                if self.session_operations {
                    self.leave_maintenance(Status::Success, None);
                }
                self.dispatch_retry(step, *round)
            }
            (Next::RetryRequest, Continuation::BeforeStep) => Err(Fault::CompletionKind),
        }
    }
}
