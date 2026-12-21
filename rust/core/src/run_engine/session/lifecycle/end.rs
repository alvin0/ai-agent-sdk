//! Close one lifecycle scope and check its final callback receipt.
use super::{EffectId, Fault, JsonSession, Reply, Request, WireFault};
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
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    id: EffectId,
    reply: Reply,
}

impl JsonSession {
    pub fn end_lifecycle(&mut self, input: &str) -> Result<String, WireFault> {
        let Input {
            reason,
            conversation_id,
        } = decode(input)?;
        self.check_admission()?;
        let Some(host) = &mut self.lifecycle else {
            return encode(&None::<Effect>);
        };
        if host.ending.is_some() {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        host.terminated = !matches!(reason, End::Error);
        let Some(intent) = host.state.end(reason) else {
            return encode(&None::<Effect>);
        };
        let Some(wave) = host.registry.wave(intent.event(), intent.subject()) else {
            return encode(&None::<Effect>);
        };
        let id = EffectId(self.next_effect);
        self.next_effect = self
            .next_effect
            .checked_add(1)
            .ok_or(WireFault::Run(Fault::IdExhausted))?;
        let request = Request::for_intent(wave.clone(), intent);
        let output = encode(&Effect {
            agent_id: host.worker.as_ref().map(|worker| worker.agent_id.clone()),
            agent_type: host.worker.as_ref().map(|worker| worker.agent_type.clone()),
            id,
            request,
            conversation_id,
        })?;
        host.ending = Some((id, wave));
        Ok(output)
    }

    pub fn finish_lifecycle(&mut self, receipt: &str) -> Result<String, WireFault> {
        let Receipt { id, reply } = decode(receipt)?;
        let host = self.lifecycle.as_mut().ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if host.ending.as_ref().is_none_or(|(expected, _)| *expected != id) {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        let (_, wave) = host.ending.take().ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let (result, _) = host
            .registry
            .settle(wave, reply)
            .map_err(|_| WireFault::Run(Fault::CompletionKind))?;
        encode(&result.into_system_messages())
    }
}
