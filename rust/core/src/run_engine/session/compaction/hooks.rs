//! Pause after pressure admission and before pruning. Never resend the transcript.
use super::{CompactionTrigger, Fault, JsonSession, Request, WireFault, encode, plan_phase::Estimate};
use crate::run_engine::lifecycle_hooks::{
    compact::Action,
    dispatch::{Reply, Wave},
};
use serde::Serialize;

#[derive(Serialize)]
pub(super) struct Hook {
    pub(super) wave: Wave,
    pub(super) trigger: CompactionTrigger,
    /// Where the run is that compacts its history.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) turn: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) step: Option<u32>,
}

pub(in crate::run_engine::session) struct PendingHook {
    id: String,
    wave: Wave,
    pub(super) candidate: Option<(Request, Estimate)>,
}

impl JsonSession {
    pub(super) fn compact_wave(&self, trigger: CompactionTrigger, completed: bool) -> Option<Hook> {
        let subject = match trigger {
            CompactionTrigger::Pressure => "pressure",
            CompactionTrigger::ContextOverflow => "context-overflow",
            CompactionTrigger::Manual => "manual",
        };
        let wave = self.lifecycle.as_ref()?.registry.compact_wave(subject, completed)?;
        let run = self.active.as_ref().map(|active| &active.run);
        Some(Hook {
            wave,
            trigger,
            turn: run.map(|run| run.config.turn),
            step: run.map(|run| run.steps),
        })
    }

    pub(super) fn pause_compact(
        &mut self,
        hook: Hook,
        request: Request,
        estimate: Estimate,
    ) -> Result<String, WireFault> {
        #[derive(Serialize)]
        struct Before<'a> {
            hook: &'a Hook,
        }
        let packet = encode(&Before { hook: &hook })?;
        self.compact_hook = Some(Box::new(PendingHook {
            id: request.id.clone(),
            wave: hook.wave,
            candidate: Some((request, estimate)),
        }));
        Ok(packet)
    }

    pub(super) fn remember_post_hook(&mut self, id: &str, hook: &Hook) {
        self.compact_hook = Some(Box::new(PendingHook {
            id: id.to_owned(),
            wave: hook.wave.clone(),
            candidate: None,
        }));
    }

    pub(super) fn settle_compact_wave(&mut self, wave: Wave, reply: Reply, after: bool) -> Result<Action, WireFault> {
        let registry = &self
            .lifecycle
            .as_ref()
            .ok_or(WireFault::Run(Fault::CompletionOrder))?
            .registry;
        let (action, delivery) = registry.settle_compact(wave, reply).map_err(WireFault::Run)?;
        if let Some(active) = &mut self.active {
            active
                .run
                .keep_compact_hooks(delivery, &action)
                .map_err(WireFault::Run)?;
        } else if let Some(operation) = &mut self.operation {
            operation.hear(delivery.handled, after);
        }
        Ok(action)
    }

    /// Settles the hooks. An abort while they ran keeps the summary from starting.
    pub(super) fn resume_compact_hook(&mut self, id: &str, reply: Reply, aborted: bool) -> Result<String, WireFault> {
        let invalid = || WireFault::Run(Fault::CompletionOrder);
        if self.compact_hook.as_ref().is_none_or(|pending| pending.id != id) {
            return Err(invalid());
        }
        let pending = self.compact_hook.take().ok_or_else(invalid)?;
        let action = self.settle_compact_wave(pending.wave, reply, pending.candidate.is_none())?;
        match (action, pending.candidate) {
            (Action::Stop(message), _) => encode(&serde_json::json!({"stop":message})),
            (Action::Proceed(instructions), Some((request, estimate))) if !aborted => {
                self.start_summary(request, estimate, instructions)
            }
            (Action::Block | Action::Proceed(_), _) => Ok("null".to_owned()),
        }
    }
}
