//! Claim activated skills once per session generation, including restored activations.
use super::{
    Event,
    admission::Delivery,
    data::HookLoadReason,
    dispatch::{Registry, Reply, Wave},
    typed::{HookBatch, HookInput},
};
use crate::run_engine::{
    Completion, EffectId, Fault,
    agent::Error,
    wire::{WireFault, encode},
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
pub(in crate::run_engine) struct Skill {
    id: String,
    source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine) enum Input {
    Start { active: VecDeque<Skill> },
    Reply(Reply),
}

impl Input {
    pub(in crate::run_engine) fn typed(
        answer: Option<Completion>,
        active: impl FnOnce() -> Vec<crate::skill::sdk::SkillSummary>,
    ) -> Result<Self, Error> {
        match answer {
            Some(Completion::LifecycleAdmission { id: EffectId(0), reply }) => Ok(Self::Reply(reply)),
            Some(_) => Err(Error::host("invalid skill hook response")),
            None => Ok(Self::Start {
                active: active()
                    .into_iter()
                    .map(|row| Skill {
                        id: row.id,
                        source: row.source,
                    })
                    .collect(),
            }),
        }
    }
}

pub(in crate::run_engine) enum Action {
    Done,
    Stop(String),
    Dispatch(Box<Wave>, Skill),
}

impl Action {
    pub(in crate::run_engine) fn packet(self) -> Result<String, WireFault> {
        match self {
            Self::Done => Ok("null".into()),
            Self::Stop(message) => encode(&serde_json::json!({"stop":message})),
            Self::Dispatch(wave, skill) => {
                let payload = crate::agent_definition::activation(skill.source, skill.id);
                encode(&serde_json::json!({"wave":wave,"payload":payload}))
            }
        }
    }

    pub(in crate::run_engine) fn batch(
        self,
        conversation: &str,
        run: &str,
        place: Option<(u32, u32)>,
    ) -> Result<Option<HookBatch>, Error> {
        match self {
            Self::Done => Ok(None),
            Self::Stop(message) => Err(Error::hook_handler(message)),
            Self::Dispatch(wave, skill) => {
                let mut input = HookInput::from_activation(skill.source, skill.id);
                input.conversation_id = Some(conversation.to_owned());
                input.run_id = Some(run.to_owned());
                if let Some((turn, step)) = place {
                    input.turn = Some(turn);
                    input.step = Some(step);
                }
                HookBatch::wave(EffectId(0), *wave, input).map(Some)
            }
        }
    }
}

impl Activations {
    pub(in crate::run_engine) fn advance(
        &mut self,
        registry: &Registry,
        input: Input,
        delivery: &mut Delivery,
    ) -> Result<Action, WireFault> {
        match input {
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
                    return Ok(Action::Stop(message));
                }
            }
        }
        while let Some(skill) = self.queue.pop_front() {
            if !self.claimed.insert(skill.id.clone()) {
                continue;
            }
            self.pending = registry.wave(Event::InstructionsLoaded, Some(HookLoadReason::SkillActivated.name()));
            if let Some(wave) = &self.pending {
                return Ok(Action::Dispatch(Box::new(wave.clone()), skill));
            }
        }
        Ok(Action::Done)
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
