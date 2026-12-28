use super::{AgentRun, Fault, Preparation, SlotId, Step, ToolFailure, ToolPreparation};

impl AgentRun {
    pub(super) fn reject_exclusive_program(
        &mut self,
        step: &mut Step,
        slot: SlotId,
        preparation: ToolPreparation,
    ) -> Result<(), Fault> {
        if matches!(
            preparation,
            ToolPreparation::Ready {
                mode: super::Mode::Exclusive,
                ..
            }
        ) {
            return Err(Fault::CompletionKind);
        }
        self.continue_tool_preparation(step, slot, preparation)
    }

    pub(super) fn continue_tool_preparation(
        &mut self,
        step: &mut Step,
        slot: SlotId,
        preparation: ToolPreparation,
    ) -> Result<(), Fault> {
        if self.scheduled()?.group.first.is_some() {
            return self.collect_group(step, slot, preparation);
        }
        if let Some(preparation) = self.admit_preparation(step, slot, preparation)? {
            return self.apply_preparation(step, slot, preparation);
        }
        Ok(())
    }

    pub(super) fn apply_preparation(
        &mut self,
        step: &mut Step,
        slot: SlotId,
        preparation: ToolPreparation,
    ) -> Result<(), Fault> {
        let name = self.policy_name(slot)?;
        let mode = self.preparation_mode(&name, &preparation);
        let action = match (self.scheduled()?.refused.take(), preparation) {
            (Some(result), _) => self.scheduled()?.decline(slot, mode, result)?,
            (None, ToolPreparation::Failed { error }) => self.scheduled()?.fail(slot, mode, error)?,
            (None, ToolPreparation::Ready { .. }) if self.invalid_program_mode(slot, mode)? => {
                let error = ToolFailure {
                    extra: Default::default(),
                    code: crate::agent_loop::program_constants::CONFIGURATION.into(),
                    message: "this program tool must be exclusive and must not be budget-exempt".into(),
                };
                self.scheduled()?.fail(slot, mode, error)?
            }
            (None, ToolPreparation::Ready { args, .. }) if self.has_tool_policies() => {
                return self.start_authorization(step, slot, (args, mode));
            }
            (None, ToolPreparation::Ready { args, .. }) => {
                let allowed = Preparation::Allowed { args, mode };
                self.scheduled()?.queue.prepared(slot, allowed)?
            }
        };
        self.issue_action(step, action)
    }
}

impl super::ScheduledTools {
    pub(super) fn unknown_tool(&mut self, slot: SlotId, call: &super::ToolCall) -> Result<super::Action, Fault> {
        let error = ToolFailure {
            extra: Default::default(),
            code: "UNKNOWN_TOOL".into(),
            message: format!("no tool named \"{}\" is available", call.tool_name),
        };
        self.fail(slot, super::Mode::Exclusive, error)
    }
}
