//! Look ahead up to the parallel limit, carrying the first exclusive preparation into the next group.
//! Cancellation can suppress a body but cannot split the announcements of a parallel group.
use super::{AgentRun, Fault, Mode, Phase, SlotId, Step, ToolCall, ToolPreparation, Transition};
use crate::run_engine::catalog::Registration;
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct Group {
    pub(super) first: Option<(SlotId, ToolCall)>,
    pub(super) current: Option<SlotId>,
    ready: VecDeque<(SlotId, ToolPreparation)>,
    parallel: VecDeque<String>,
}

impl Group {
    pub(super) fn take(&mut self, slot: SlotId) -> Option<ToolPreparation> {
        if self.ready.front()?.0 != slot {
            return None;
        }
        self.current = Some(slot);
        self.parallel.pop_front();
        self.ready.pop_front().map(|(_, answer)| answer)
    }

    pub(super) fn announces(&mut self, call: &ToolCall) -> bool {
        if self.parallel.front() == Some(&call.call_id) {
            self.parallel.pop_front();
            return true;
        }
        false
    }
}

impl AgentRun {
    pub(in crate::run_engine) fn classifying_group(&self) -> bool {
        matches!(&self.phase, Phase::ScheduledTools(batch) if batch.group.first.is_some())
    }

    pub(in crate::run_engine) fn prepared_ahead(&self, slot: SlotId) -> bool {
        matches!(&self.phase, Phase::ScheduledTools(batch) if batch.group.current == Some(slot))
    }

    pub(super) fn preview_tool(&self, call: &ToolCall, head: bool) -> Option<Registration> {
        let tool = self.offered_tool(&call.tool_name)?;
        // A reserved program publishes its parent call before parsing or opening the child port.
        if !tool.callback || self.programs.as_ref().is_some_and(|p| p.registered(&call.tool_name)) {
            return None;
        }
        let before = head
            && self.opened.surface == crate::run_engine::session_stream::Surface::Agent
            && self.config.tool_policy.iter().any(|policy| policy.before);
        (tool.classify || before).then_some(tool)
    }

    pub(super) fn collect_group(
        &mut self,
        step: &mut Step,
        slot: SlotId,
        preparation: ToolPreparation,
    ) -> Result<(), Fault> {
        let batch = self.scheduled()?;
        let count = batch.group.ready.len();
        let call = if count == 0 {
            batch.group.first.clone()
        } else {
            batch.queue.sibling(count)
        };
        let (expected, call) = call.ok_or(Fault::CompletionOrder)?;
        if expected != slot {
            return Err(Fault::CompletionOrder);
        }
        let parallel = self.preparation_mode(&call.tool_name, &preparation) == Mode::Parallel;
        let batch = self.scheduled()?;
        batch.group.ready.push_back((slot, preparation));
        if parallel {
            batch.group.parallel.push_back(call.call_id);
        }
        if parallel
            && let Some((id, next)) = batch.queue.sibling(batch.group.ready.len())
            && let Some(tool) = self.preview_tool(&next, false)
        {
            let (_, pipeline) = self.call_deadlines(id, tool)?;
            let Transition::Host(effect) = self.ask_host((id, next), tool.id, (pipeline, false))? else {
                return Err(Fault::CompletionKind);
            };
            step.effects.push(*effect);
            return Ok(());
        }
        let group = &mut self.scheduled()?.group;
        let first = group.first.take().ok_or(Fault::CompletionOrder)?;
        let answer = group.take(first.0).ok_or(Fault::CompletionOrder)?;
        self.admit_group_member(step, first, answer)?;
        Ok(())
    }
}
