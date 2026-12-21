use super::{AgentRun, Fault, SlotId, ToolCall, ToolOutcome};
use crate::run_engine::catalog::Registration;

impl AgentRun {
    pub(super) fn guard_or_tool_budget(
        &mut self,
        slot: SlotId,
        call: &ToolCall,
        tool: Option<Registration>,
    ) -> Result<Option<ToolOutcome>, Fault> {
        let eligible = tool.filter(|tool| !tool.budget_exempt).map(|tool| tool.id);
        let mut round = std::mem::take(&mut self.scheduled()?.guard);
        let result = crate::run_engine::loop_guard::Guard::reject(&mut round, slot, call, eligible);
        self.scheduled()?.guard = round;
        Ok(result?.or_else(|| tool.and_then(|tool| self.decline_tool_budget(tool.budget_exempt))))
    }
}
