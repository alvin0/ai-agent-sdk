//! Start and retire a program on its admitted tool slot.
use super::runtime::{ActivationLimits, Attachment};
use crate::run_engine::{AgentRun, EffectId, Fault, SlotId, ToolSettlement, protocol::ToolSettlementOutcome};

impl AgentRun {
    pub(in crate::run_engine) fn invalid_program_mode(
        &mut self,
        slot: SlotId,
        mode: crate::run_engine::ToolMode,
    ) -> Result<bool, Fault> {
        if self.programs.is_none() {
            return Ok(false);
        }
        let tool = self.policy_name(slot)?;
        if !self
            .programs
            .as_ref()
            .is_some_and(|programs| programs.registered(&tool))
        {
            return Ok(false);
        }
        let registration = self.tool_catalog.get(&tool).ok_or(Fault::CompletionOrder)?;
        Ok(mode != crate::run_engine::ToolMode::Exclusive || registration.budget_exempt)
    }

    pub(in crate::run_engine) fn open_program_tool(
        &mut self,
        (slot, id): (SlotId, EffectId),
    ) -> Result<Option<Attachment>, Fault> {
        if self.programs.is_none() {
            return Ok(None);
        }
        let name = self.policy_name(slot)?;
        let registration = self.tool_catalog.get(&name).ok_or(Fault::CompletionOrder)?;
        let owner = registration.id;
        let remaining = self
            .program_budget_remaining()
            .map(|available| available.saturating_sub(u32::from(!registration.budget_exempt)));
        let call = self.scheduled_call_id(slot)?;
        let place = (self.config.turn, self.steps);
        let asks = self.deep.as_ref().and(self.config.user_input);
        let asks = asks.map(|policy| super::Asks { policy, place });
        let Some(programs) = self.programs.as_mut() else {
            return Err(Fault::CompletionOrder);
        };
        programs.activate(
            (id, slot),
            (&name, owner, call),
            ActivationLimits {
                place,
                lifecycle: self.lifecycle.as_ref().map(|run| std::sync::Arc::clone(&run.registry)),
                callbacks: &self.config.tool_policy,
                broker: self.config.approval_broker,
                checkpoint: self.config.hooks.checkpoint,
                legacy_errors: self.config.legacy_tool_errors,
                pipeline: self.config.max_tool_duration,
                remaining,
                max_result_bytes: self.config.max_tool_result_bytes,
                calls: self.ledger.tool_cap(),
                asks,
            },
        )
    }

    /// A nested call waits for no person any more.
    pub(in crate::run_engine) fn hear_answer(&mut self, answered: &super::Answered) {
        self.count_wait(&answered.ended);
        if let Some(run) = &mut self.deep {
            if answered.heard() {
                run.answered_clarification();
            }
            run.left |= answered.left;
        }
    }

    /// Settle the programs that ended. The run ends if this returns false.
    pub(in crate::run_engine) fn finish_program_tools(
        &mut self,
        results: &mut [ToolSettlement],
    ) -> Result<bool, Fault> {
        if self.programs.is_none() {
            return Ok(true);
        }
        for result in results {
            let counts = self
                .programs
                .as_mut()
                .ok_or(Fault::CompletionOrder)?
                .finish(result.slot)?;
            let Some(summary) = counts else {
                continue;
            };
            let super::work::Summary {
                started,
                charged,
                conclusion,
                fatal,
                stop,
                open,
            } = summary;
            self.left_child = open;
            if !self.ledger.start_tools(started) {
                return Ok(false);
            }
            self.tool_calls = self.tool_calls.checked_add(charged).ok_or(Fault::IdExhausted)?;
            self.charge_program_tools(charged)?;
            if let Some(thrown) = fatal {
                result.outcome = ToolSettlementOutcome::Fault(thrown);
            } else if let Some(message) = stop {
                result.outcome = ToolSettlementOutcome::Stopped(message);
            } else {
                self.tool_conclusion = conclusion;
            }
        }
        Ok(true)
    }
}
