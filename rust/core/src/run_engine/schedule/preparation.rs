use super::{AgentRun, Fault, Preparation, SlotId, Step, ToolFailure, ToolOutcome, ToolPreparation};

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
        let preparation = match preparation {
            ToolPreparation::Ready { mode, .. } if self.invalid_program_mode(slot, mode)? => ToolPreparation::Failed {
                error: ToolFailure {
                    code: crate::agent_loop::program_constants::CONFIGURATION.into(),
                    message: "this program tool must be exclusive and must not be budget-exempt".into(),
                },
            },
            prepared => prepared,
        };
        if let ToolPreparation::Ready { args, mode } = preparation
            && (self.lifecycle.is_some() || !self.config.tool_policy.is_empty() || self.config.approval_broker)
        {
            return self.start_authorization(step, slot, (args, mode));
        }
        let scheduled = self.scheduled()?;
        let prepared = match preparation {
            ToolPreparation::Ready { args, mode } => Preparation::Allowed { args, mode },
            ToolPreparation::Failed { error } => {
                scheduled.ready_results.insert(
                    slot,
                    ToolOutcome {
                        error: Some(error),
                        ..ToolOutcome::default()
                    }
                    .into(),
                );
                Preparation::Declined
            }
        };
        let action = scheduled.queue.prepared(slot, prepared)?;
        self.issue_action(step, action)
    }
}

impl super::ScheduledTools {
    pub(super) fn unknown_tool(&mut self, slot: SlotId, call: super::ToolCall) -> Result<super::Transition, Fault> {
        let error = ToolFailure {
            code: "UNKNOWN_TOOL".into(),
            message: format!("no tool named \"{}\" is available", call.tool_name),
        };
        let result = ToolOutcome {
            error: Some(error),
            ..ToolOutcome::default()
        };
        self.decline(slot, call, result)
    }
}
