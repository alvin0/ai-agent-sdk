//! A session claims each activated skill once, including restored activations.
//! The catalog and the live functions stay in the host.
use super::{
    Event,
    admission::Delivery,
    data::HookLoadReason,
    dispatch::{Registry, Reply, Wave},
};
use crate::run_engine::{
    Fault,
    wire::{WireFault, decode, encode},
};
use serde::Deserialize;
use std::collections::{HashSet, VecDeque};

#[derive(Default)]
pub(in crate::run_engine) struct Activations {
    claimed: HashSet<String>,
    queue: VecDeque<Skill>,
    pending: Option<Wave>,
}

#[derive(Deserialize)]
struct Skill {
    id: String,
    source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
enum Input {
    Start { active: VecDeque<Skill> },
    Reply(Reply),
}

impl Activations {
    pub(in crate::run_engine) fn advance(
        &mut self,
        registry: &Registry,
        input: &str,
        delivery: &mut Delivery,
    ) -> Result<String, WireFault> {
        match decode(input)? {
            Input::Start { active } => {
                registry.catalog.get_or_init(|| ());
                self.queue = active;
                self.pending = None;
            }
            Input::Reply(reply) => {
                let wave = self.pending.take().ok_or(WireFault::Run(Fault::CompletionOrder))?;
                let (mut output, _) = registry
                    .settle(wave, reply)
                    .map_err(|_| WireFault::Run(Fault::CompletionKind))?;
                let stop = output.stop.take();
                delivery.append(Event::InstructionsLoaded, output);
                if let Some(message) = stop {
                    self.queue.clear();
                    return encode(&serde_json::json!({ "stop": message }));
                }
            }
        }
        self.next(registry)
    }

    fn next(&mut self, registry: &Registry) -> Result<String, WireFault> {
        while let Some(skill) = self.queue.pop_front() {
            if !self.claimed.insert(skill.id.clone()) {
                continue;
            }
            self.pending = registry.wave(Event::InstructionsLoaded, Some(HookLoadReason::SkillActivated.name()));
            if let Some(wave) = &self.pending {
                let payload = crate::agent_definition::activation(skill.source, skill.id);
                return encode(&serde_json::json!({ "wave": wave, "payload": payload }));
            }
        }
        Ok("null".into())
    }
}

impl crate::run_engine::AgentRun {
    /// Publish before the prompt or the batch reply that was waiting on discovery.
    pub(in crate::run_engine) fn deliver_activations(&mut self, step: &mut crate::run_engine::Step) {
        let Some(run) = self.lifecycle.as_mut() else { return };
        let Some(mut delivery) = run.activations.take() else {
            return;
        };
        delivery.conversation_id.clone_from(&run.conversation_id);
        let run_id = run.run_id.clone();
        let place = run.begun.map_or((None, None), |(turn, step)| (Some(turn), Some(step)));
        step.events
            .extend(super::work::accept_delivery(self, *delivery, &run_id, place));
    }
}
