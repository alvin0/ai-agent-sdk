//! Prepare the head before announcing it. A sibling sees the state after that head has started.
use super::{AgentRun, Fault, Phase, SlotId, Step, ToolCall, ToolPreparation};
use crate::run_engine::catalog::Registration;

#[derive(Default)]
pub(super) struct Group {
    pub(super) first: Option<(SlotId, ToolCall)>,
    pub(super) current: Option<SlotId>,
}

impl AgentRun {
    pub(in crate::run_engine) fn classifying_group(&self) -> bool {
        matches!(&self.phase, Phase::ScheduledTools(batch) if batch.group.first.is_some())
    }

    pub(in crate::run_engine) fn prepared_ahead(&self, slot: SlotId) -> bool {
        matches!(&self.phase, Phase::ScheduledTools(batch) if batch.group.current == Some(slot))
    }

    pub(super) fn preview_tool(&self, call: &ToolCall) -> Option<Registration> {
        let tool = self.offered_tool(&call.tool_name)?;
        // A reserved program publishes its parent call before parsing or opening the child port.
        if !tool.callback || self.programs.as_ref().is_some_and(|p| p.registered(&call.tool_name)) {
            return None;
        }
        let before = self.opened.surface == crate::run_engine::session_stream::Surface::Agent
            && self.config.tool_policy.iter().any(|policy| policy.before);
        (tool.classify || before).then_some(tool)
    }

    pub(super) fn admit_head(
        &mut self,
        step: &mut Step,
        slot: SlotId,
        preparation: ToolPreparation,
    ) -> Result<(), Fault> {
        let group = &mut self.scheduled()?.group;
        let (expected, call) = group.first.take().ok_or(Fault::CompletionOrder)?;
        if expected != slot {
            return Err(Fault::CompletionOrder);
        }
        group.current = Some(slot);
        let refused = self.announce_call(step, slot, &call)?;
        self.scheduled()?.refused = refused;
        self.apply_preparation(step, slot, preparation)
    }
}
