//! A caller can filter, replace or suppress the task memory for every request.
use super::AgentRun;
use crate::model::Message;
use crate::run_engine::{
    Effect,
    memory::{Memory, RunPolicy},
    store_call::call,
    trace::message_id,
    wire::WireFault,
};
use std::sync::Arc;

pub(super) fn capture(owner: u32, input: &Message) -> Result<(), WireFault> {
    call::<serde::de::IgnoredAny>(owner, "captureOriginalObjective", &[input]).map(drop)
}

pub(super) fn render(owner: u32, id: String, policy: RunPolicy) -> Result<Option<Arc<Message>>, WireFault> {
    let text = call(owner, "render", &[policy.max_injected_chars])?;
    Ok(Memory::prompt(id, text).map(Arc::new))
}

pub(super) fn project_stores(
    binding: Option<(u32, RunPolicy)>,
    log: &crate::run_engine::history_log::HistoryLog,
    run: &mut AgentRun,
    effects: &mut [Effect],
) -> Result<(), WireFault> {
    log.project_caller(&run.history, effects)?;
    project(binding, run, effects)
}

fn project(binding: Option<(u32, RunPolicy)>, run: &mut AgentRun, effects: &mut [Effect]) -> Result<(), WireFault> {
    let Some((owner, policy)) = binding else { return Ok(()) };
    for effect in effects {
        let messages = match effect {
            Effect::BeforeStep { messages, .. } => messages,
            Effect::Model { messages, .. } | Effect::CheckpointModel { messages, .. }
                if !run.config.hooks.needs_before_step() =>
            {
                &mut **messages
            }
            _ => continue,
        };
        let id = message_id(
            b"agent-sdk task memory\0",
            run.config.trace_id.as_bytes(),
            u64::from(run.steps),
        );
        let prompt = render(owner, id, policy)?;
        if run.config.hooks.needs_before_step() {
            let old = usize::from(run.memory_prompt.is_some()).min(messages.len());
            messages.splice(..old, prompt.iter().cloned());
            run.memory_prompt = prompt;
        } else {
            messages.splice(..0, prompt);
        }
    }
    Ok(())
}
