//! Commit accepted lifecycle rewrites at the original visible row.
use super::{Fault, JsonSession, WireFault, lifecycle::Host};
use crate::run_engine::{
    HistoryEvent,
    history_log::Write,
    history_surface::{Operation, Replacement},
    lifecycle_hooks::prompts::{StoredPrompt, rewritten_prompt},
    trace::message_id,
};

impl JsonSession {
    pub(super) fn accept_stored_lifecycle_prompt(
        &mut self,
        host: &mut Host,
        mut prompt: StoredPrompt,
        (run_id, at): (&str, &str),
    ) -> Result<(), WireFault> {
        if prompt.rewritten {
            let target = self
                .log
                .surface()
                .nth(prompt.row)
                .filter(|entry| prompt.matches(entry.message))
                .ok_or(WireFault::Run(Fault::CompletionOrder))?;
            let sequence = target.seq;
            let order = u64::try_from(prompt.row).map_err(|_| WireFault::Run(Fault::IdExhausted))?;
            let id = message_id(b"agent-sdk lifecycle history\0", run_id.as_bytes(), order);
            prompt.message = rewritten_prompt(prompt.message, id);
            let row = self
                .history
                .get_mut(prompt.row)
                .ok_or(WireFault::Run(Fault::CompletionOrder))?;
            self.log.append_batch(vec![Write {
                event: HistoryEvent::User {
                    message: prompt.message.clone(),
                },
                surface_op: Operation::Replace(Replacement::single(target.seq)),
            }])?;
            *row = prompt.message.clone();
            self.rewrite_captured_lifecycle_objective(sequence, &prompt.message, at)?;
        }
        host.mark_stored(&prompt);
        Ok(())
    }

    fn rewrite_captured_lifecycle_objective(
        &mut self,
        sequence: crate::run_engine::history_surface::Sequence,
        message: &crate::model::Message,
        at: &str,
    ) -> Result<(), WireFault> {
        if let Some(memory) = self.memory.as_mut()
            && self.memory_policy.is_some_and(|policy| policy.auto_capture_objective)
        {
            let snapshot = self.log.snapshot();
            if let Some(owner) = self.config.caller_memory {
                let original = snapshot.message_ancestry(sequence).collect::<Vec<_>>();
                return crate::run_engine::store_call::call(owner, "rewriteCapturedObjective", &(original, message));
            }
            memory.write(|memory| {
                memory
                    .rewrite_objective(snapshot.message_ancestry(sequence), message, at)
                    .map_err(WireFault::Run)
            })?;
        }
        Ok(())
    }
}
