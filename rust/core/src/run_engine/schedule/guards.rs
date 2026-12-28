use super::{AgentRun, Fault, SlotId, ToolCall, ToolOutcome};
use crate::run_engine::{
    catalog::Registration,
    loop_guard::{Guard, Key, Round},
    step_budget::Budget,
    token_budget::Stop,
};

impl AgentRun {
    /// Weighs a batch before its first call starts. The window of a confirmation has its own
    /// rules, there only spent tokens count.
    pub(super) fn guard_batch(&mut self, calls: &[ToolCall]) -> Round {
        let keys = calls
            .iter()
            .map(|call| Key::new(call.tool_name.clone(), &call.raw_arguments))
            .collect();
        let limited = !self.confirmation_window();
        let mut round = self.loop_guard.round(keys, limited);
        let spent = if matches!(self.token_stop, Some(Stop::Exhausted)) {
            Some(Budget::Tokens)
        } else {
            (limited && self.work_time_spent()).then_some(Budget::Time)
        };
        let budgeted = calls.iter().enumerate().filter(|(index, call)| {
            let exempt = self
                .tool_catalog
                .get(&call.tool_name)
                .is_some_and(|tool| tool.budget_exempt);
            !exempt && !round.repeats(*index)
        });
        let wall = self.exceeds_tool_budget(budgeted.count());
        round.weigh(spent, (wall, self.usage_required));
        round
    }

    pub(super) fn guard_or_tool_budget(
        &mut self,
        slot: SlotId,
        call: &ToolCall,
        tool: Option<Registration>,
    ) -> Result<Option<ToolOutcome>, Fault> {
        // An unknown tool spends the budget like any other tool without an exemption.
        let exempt = tool.is_some_and(|tool| tool.budget_exempt);
        let limited = (!exempt, tool.filter(|_| !exempt).map(|tool| tool.id));
        let mut round = std::mem::take(&mut self.scheduled()?.guard);
        let result = Guard::reject(&mut round, slot, call, limited);
        self.scheduled()?.guard = round;
        Ok(result?.or_else(|| self.decline_tool_budget(exempt)))
    }
}
