//! Publish a batch of around-tool continuations without storing host promises.
use super::{AgentRun, Effect, Fault, HostValueId, SlotId, Step, ToolOutcome};
use crate::run_engine::{
    ToolSettlement,
    around_detached::Ticket,
    protocol::ToolSettlementOutcome,
    tool_around_wave::{Reply, Root, Start, Value, Wave},
};

impl AgentRun {
    pub(super) fn start_around(
        &mut self,
        (slot, args): (SlotId, HostValueId),
        deadline: Option<crate::run_engine::tool_deadline::ToolDeadline>,
    ) -> Result<Option<Start>, Fault> {
        let policies = self
            .config
            .tool_policy
            .iter()
            .filter(|row| row.around)
            .map(|row| row.id)
            .collect::<Vec<_>>();
        if policies.is_empty() {
            return Ok(None);
        }
        let legacy_errors = self.config.legacy_tool_errors;
        let scheduler = self.scheduled()?;
        let fresh = scheduler.around.is_none();
        let pipeline = scheduler.pipeline.contains(&slot);
        let wave = scheduler
            .around
            .get_or_insert_with(|| Box::new(Wave::new(legacy_errors)));
        let action = wave.admit((slot, args, deadline), (policies, pipeline))?;
        Ok(Some(Start { action, fresh }))
    }

    pub(super) fn continue_around(&mut self, step: &mut Step, replies: Vec<Reply>) -> Result<(), Fault> {
        let scheduler = self.scheduled()?;
        let wave = scheduler.around.as_mut().ok_or(Fault::CompletionOrder)?;
        let actions = wave.resume(replies)?;
        if !wave.finished() {
            step.effects.push(Effect::ContinueAround {
                id: self.next_id()?,
                actions,
            });
            return Ok(());
        }
        let mut wave = scheduler.around.take().ok_or(Fault::CompletionOrder)?;
        let roots = wave.take_roots()?;
        if wave.pending_continuations() || !actions.is_empty() {
            let id = self.next_id()?;
            step.detached_around = Some(Ticket::new(id, wave, actions));
        }
        let results = roots
            .into_iter()
            .map(|(slot, reply)| {
                let outcome = match reply {
                    Root::PipelineTimedOut => ToolSettlementOutcome::PipelineTimedOut,
                    Root::Value(Value::Returned { result }) => {
                        let result = result.accept()?;
                        ToolSettlementOutcome::Result {
                            result: Box::new(ToolOutcome {
                                admitted: true,
                                content: Some(result.content),
                                error: result.error,
                                value: result.value,
                                meta: result.meta,
                                additional_context: result.additional_context,
                                concludes_turn: result.concludes_turn.unwrap_or(false),
                                ..ToolOutcome::default()
                            }),
                        }
                    }
                    Root::Value(Value::Threw(thrown)) => ToolSettlementOutcome::Fault(thrown),
                };
                Ok(ToolSettlement { slot, outcome })
            })
            .collect::<Result<_, Fault>>()?;
        if let Some(next) = self.settle_tools(step, results)? {
            self.issue_action(step, next)?;
        }
        Ok(())
    }
}
