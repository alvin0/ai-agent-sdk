//! Hold a model request while the session performs context maintenance effects.
use super::{
    AgentRun, CompactionTrigger, Effect, Fault, Pending, Phase, Step,
    maintenance_rounds::{Next, Receipt},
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

    pub(super) fn finish_maintenance(&mut self, step: &mut Step, failed: bool) -> Result<(), Fault> {
        let Phase::Maintaining(goal) = std::mem::replace(&mut self.phase, Phase::Ready) else {
            return Err(Fault::CompletionKind);
        };

        if self.complete_compact_hooks(step)? {
            return Ok(());
        }
        if self.usage_required {
            return self.stop_for_usage(step, vec![]);
        }
        if let Some(stop) = self.token_stop.take() {
            return self.stop_for_token_ceiling(step, vec![], stop);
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
            (Next::Dispatch, Continuation::BeforeStep) => self.begin_work_step(step),
            (Next::Dispatch, Continuation::Overflow(round)) => self.dispatch_error_hook(step, *round),
            (Next::RetryRequest, Continuation::Overflow(round)) => self.dispatch_retry(step, *round),
            (Next::RetryRequest, Continuation::BeforeStep) => Err(Fault::CompletionKind),
        }
    }
}
