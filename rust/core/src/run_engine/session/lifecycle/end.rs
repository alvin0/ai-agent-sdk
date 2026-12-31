//! Close one lifecycle scope and check its final callback receipt.
use super::{EffectId, Fault, Host, JsonSession, Reply, Request, WireFault};
use crate::run_engine::{
    lifecycle_hooks::session::End,
    wire::{decode, encode},
};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Input {
    reason: End,
    conversation_id: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Effect {
    #[serde(skip_serializing_if = "Option::is_none")]
    agent_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent_type: Option<String>,
    id: EffectId,
    request: Request,
    conversation_id: String,
    /// A run without a session, or a run that fails, ends inside its last step.
    #[serde(skip_serializing_if = "Option::is_none")]
    turn: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    step: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    id: EffectId,
    reply: Reply,
}

impl JsonSession {
    pub(in crate::run_engine::session) fn shutdown(
        &mut self,
        reason: End,
        conversation_id: String,
    ) -> Result<Option<crate::run_engine::agent::HookBatch>, crate::run_engine::agent::Error> {
        let Some(host) = self.lifecycle.as_mut() else {
            return Ok(None);
        };
        let input = Input {
            reason,
            conversation_id,
        };
        let Some(effect) = host.ending_effect(input, &mut self.next_effect, false)? else {
            return Ok(None);
        };
        crate::run_engine::agent::HookBatch::shutdown(
            effect.id,
            effect.request,
            effect.conversation_id,
            (effect.agent_id, effect.agent_type),
        )
        .map(Some)
    }
}

impl Host {
    pub(in crate::run_engine::session) fn finish_shutdown(
        &mut self,
        receipt: crate::run_engine::Completion,
    ) -> Result<(), WireFault> {
        let crate::run_engine::Completion::LifecycleAdmission { id, reply } = receipt else {
            return Err(WireFault::Run(Fault::CompletionKind));
        };
        self.settle_ending(Receipt { id, reply })?;
        Ok(())
    }
}
impl JsonSession {
    pub fn end_lifecycle(&mut self, input: &str) -> Result<String, WireFault> {
        self.check_admission()?;
        let Some(host) = &mut self.lifecycle else {
            return encode(&None::<Effect>);
        };
        host.end(input, &mut self.next_effect, self.terminal_only.is_some())
    }

    pub fn finish_lifecycle(&mut self, receipt: &str) -> Result<String, WireFault> {
        self.lifecycle
            .as_mut()
            .ok_or(WireFault::Run(Fault::CompletionOrder))?
            .finish(receipt)
    }
}

impl Host {
    pub(in crate::run_engine::session) const fn awaiting_end(&self) -> bool {
        !self.terminated || self.is_ending()
    }

    pub(in crate::run_engine::session) fn end(
        &mut self,
        input: &str,
        next_effect: &mut u32,
        inside: bool,
    ) -> Result<String, WireFault> {
        encode(&self.ending_effect(decode(input)?, next_effect, inside)?)
    }

    fn ending_effect(
        &mut self,
        input: Input,
        next_effect: &mut u32,
        inside: bool,
    ) -> Result<Option<Effect>, WireFault> {
        let Input {
            reason,
            conversation_id,
        } = input;
        if self.ending.is_some() {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        self.terminated = !matches!(reason, End::Error);
        let Some(intent) = self.state.end(reason) else {
            return Ok(None);
        };
        let Some(wave) = self.registry.wave(intent.event(), intent.subject()) else {
            return Ok(None);
        };
        let id = EffectId(*next_effect);
        *next_effect = next_effect.checked_add(1).ok_or(WireFault::Run(Fault::IdExhausted))?;
        let request = Request::for_intent(wave.clone(), intent);
        let inside = inside || matches!(reason, End::Error);
        let (turn, step) = self.begun.filter(|_| inside).unzip();
        let output = Effect {
            turn,
            step,
            agent_id: self.worker.as_ref().map(|worker| worker.agent_id.clone()),
            agent_type: self.worker.as_ref().map(|worker| worker.agent_type.clone()),
            id,
            request,
            conversation_id,
        };
        self.ending = Some((id, wave));
        Ok(Some(output))
    }

    pub(in crate::run_engine::session) const fn is_ending(&self) -> bool {
        self.ending.is_some()
    }

    pub(in crate::run_engine::session) fn finish(&mut self, receipt: &str) -> Result<String, WireFault> {
        encode(&self.settle_ending(decode(receipt)?)?)
    }

    fn settle_ending(&mut self, receipt: Receipt) -> Result<Vec<String>, WireFault> {
        let Receipt { id, reply } = receipt;
        if self.ending.as_ref().is_none_or(|(expected, _)| *expected != id) {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        let (_, wave) = self.ending.take().ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let (result, _) = self
            .registry
            .settle(wave, reply)
            .map_err(|_| WireFault::Run(Fault::CompletionKind))?;
        Ok(result.into_system_messages())
    }
}
