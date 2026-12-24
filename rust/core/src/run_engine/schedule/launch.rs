//! Open a single body only after preparation and its optional checkpoint.
use super::{AgentRun, Effect, Fault, HostValueId, SlotId, Step, ToolFailure, ToolOutcome};

impl AgentRun {
    // The pending effect authorizes a single synchronous open. Parsing and
    // classification have already succeeded. Until here no grant was resolved.
    pub(in crate::run_engine) fn open_exclusive_program(
        &mut self,
        id: crate::run_engine::EffectId,
    ) -> Result<crate::run_engine::program::Attachment, Fault> {
        use super::Pending;
        let [Pending::ExclusiveProgram(expected, slot)] = self.pending.as_slice() else {
            return Err(Fault::CompletionKind);
        };
        if *expected != id {
            return Err(Fault::CompletionOrder);
        }
        let slot = *slot;
        let name = self.policy_name(slot)?;
        let tool = self.tool_catalog.get(&name).ok_or(Fault::CompletionOrder)?.id;
        let action = self
            .scheduled()?
            .queue
            .prepared(slot, super::Preparation::Exclusive { tool })?;
        if !matches!(action, super::Action::Execute { .. }) {
            return Err(Fault::CompletionOrder);
        }
        let start = self.next_id()?;
        let port = self.open_program_tool((slot, start))?.ok_or(Fault::CompletionOrder)?;
        self.combine_settlement(slot)?.ok_or(Fault::CompletionOrder)?;
        *self.pending.first_mut().ok_or(Fault::CompletionOrder)? = Pending::SettleTools(id);
        Ok(port)
    }

    pub(super) fn start_tool(&mut self, slot: SlotId, args: HostValueId) -> Result<Effect, Fault> {
        if !self.config.hooks.checkpoint {
            return self.tool_launch(slot, args);
        }
        let scheduled = self.scheduled()?;
        let call = scheduled.calls.get(&slot).cloned().ok_or(Fault::CompletionOrder)?;
        scheduled.checkpoint = Some((slot, args));
        Ok(Effect::CheckpointTool {
            id: self.next_id()?,
            slot,
            args,
            call,
        })
    }

    fn tool_launch(&mut self, slot: SlotId, args: HostValueId) -> Result<Effect, Fault> {
        let timeout = self.scheduled()?.deadlines.get(&slot).copied();
        let id = self.next_id()?;
        let program = self.open_program_tool((slot, id))?;
        let mut review = None;
        let around = if matches!(program, Some(crate::run_engine::program::Attachment::Rejected { .. })) {
            None
        } else {
            self.charge_tool_budget(slot)?;
            use crate::run_engine::protocol::ReviewPlan;
            review = if self.observes_tool_results() {
                Some(ReviewPlan::Lifecycle)
            } else if self.config.tool_policy.iter().any(|policy| policy.after) {
                Some(ReviewPlan::Interceptor)
            } else {
                None
            };
            if review.is_some() {
                self.scheduled()?.post_args.insert(slot, args);
            }
            self.start_around((slot, args), timeout)?
        };
        let settle = if self.message_seed.is_some()
            && self.work_clock.is_none()
            && around.is_none()
            && !matches!(program, Some(crate::run_engine::program::Attachment::Rejected { .. }))
        {
            self.combine_settlement(slot)?
        } else {
            None
        };
        Ok(Effect::StartTool {
            settle,
            retain: review.map(|plan| matches!(plan, crate::run_engine::protocol::ReviewPlan::Lifecycle)),
            deadline: timeout,
            action: crate::run_engine::protocol::Launch {
                program,
                wrapped: around.is_some(),
            },
            around,
            id,
            slot,
            args,
            step: self.steps,
            turn: self.config.turn,
        })
    }

    // Session effects may perform both operations as one host capability.
    // The standalone scheduler protocol still publishes each transition.
    fn combine_settlement(&mut self, slot: SlotId) -> Result<Option<Vec<SlotId>>, Fault> {
        let scheduled = self.scheduled()?;
        if scheduled.around.is_some() || !scheduled.queue.drains_on_start() {
            return Ok(None);
        }
        let super::Action::Publish { slots } = scheduled.queue.started(slot)? else {
            return Err(Fault::CompletionOrder);
        };
        scheduled.publishing = slots;
        scheduled.started.push(slot);
        let settle = scheduled.started.clone();
        self.next_id()?; // Reserve the settlement ordinal for subsequent IDs.
        Ok(Some(settle))
    }

    pub(super) fn complete_tool_checkpoint(
        &mut self,
        step: &mut Step,
        slot: SlotId,
        failure: Option<String>,
    ) -> Result<(), Fault> {
        let scheduled = self.scheduled()?;
        let (expected, args) = scheduled.checkpoint.take().ok_or(Fault::CompletionKind)?;
        if expected != slot {
            return Err(Fault::CompletionOrder);
        }
        if let Some(message) = failure {
            scheduled.ready_results.insert(
                slot,
                ToolOutcome {
                    error: Some(ToolFailure {
                        code: "CHECKPOINT_FAILED".into(),
                        message: format!("history checkpoint failed: {message}"),
                    }),
                    ..ToolOutcome::default()
                }
                .into(),
            );
            let next = scheduled.queue.started(slot)?;
            return self.issue_action(step, next);
        }
        step.effects.push(self.tool_launch(slot, args)?);
        Ok(())
    }
}
