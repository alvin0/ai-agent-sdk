//! Pause after pressure admission and before pruning. Never resend the transcript.
use super::{Attempt, CompactionTrigger, Fault, JsonSession, Request, WireFault, encode, plan_phase::Estimate};
use crate::run_engine::lifecycle_hooks::{
    compact::Action,
    dispatch::{Reply, Wave},
};
use serde::Serialize;

#[derive(Serialize)]
pub(super) struct Hook {
    wave: Wave,
    trigger: CompactionTrigger,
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
        Some(Hook { wave, trigger })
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

    pub(super) fn post_compact(&mut self, attempt: &Attempt) -> Option<Hook> {
        let hook = self.compact_wave(attempt.trigger, true)?;
        self.compact_hook = Some(Box::new(PendingHook {
            id: attempt.id.clone(),
            wave: hook.wave.clone(),
            candidate: None,
        }));
        Some(hook)
    }

    pub(super) fn resume_compact_hook(&mut self, id: &str, reply: Reply) -> Result<String, WireFault> {
        let invalid = || WireFault::Run(Fault::CompletionOrder);
        if self.compact_hook.as_ref().is_none_or(|pending| pending.id != id) {
            return Err(invalid());
        }
        let pending = self.compact_hook.take().ok_or_else(invalid)?;
        let registry = &self.lifecycle.as_ref().ok_or_else(invalid)?.registry;
        let run = self.active.as_mut().map(|active| &mut active.run);
        let action = registry
            .settle_compact(pending.wave, reply, run)
            .map_err(WireFault::Run)?;
        match (action, pending.candidate) {
            (Action::Stop(message), _) => encode(&serde_json::json!({"stop":message})),
            (Action::Proceed(instructions), Some((request, estimate))) => {
                self.start_summary(request, estimate, instructions)
            }
            (Action::Block, _) | (Action::Proceed(_), None) => Ok("null".to_owned()),
        }
    }
}
