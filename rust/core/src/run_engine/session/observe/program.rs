//! Resume only the child publication reserved for a user observation wave.
use super::{Run, observation_fault};
use crate::run_engine::{
    EffectId, Fault,
    observation::{Action, SpanHandle, wave::Replies},
    session::Stamp,
    session_stream::ProgramTrace,
    wire::{WireFault, decode, encode},
};
use serde::{Deserialize, Serialize};

pub(super) struct Pending {
    id: EffectId,
    output: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Publication {
    kind: &'static str,
    observations: Vec<Action>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    forget_spans: Vec<SpanHandle>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Released {
    kind: &'static str,
    forget_spans: Vec<SpanHandle>,
    output: Box<serde_json::value::RawValue>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    observation: Replies,
    stamp: Stamp,
}

impl Run {
    pub(in crate::run_engine::session) fn program_changed(
        &mut self,
        id: EffectId,
        changes: &[ProgramTrace<'_>],
        (stamp, output): (&Stamp, String),
    ) -> Result<String, WireFault> {
        self.ensure_program_ready()?;
        let (wave, observer) = (&mut self.wave, &mut self.observer);
        let mut observations = Vec::new();
        for change in changes {
            let actions = match *change {
                ProgramTrace::Open(child, _) => wave.open_program_child(observer, child, stamp),
                ProgramTrace::Close(child) => wave.close_program_child(observer, child, stamp),
                ProgramTrace::Asked(request) => {
                    wave.open_program_approval(observer, request.observation_identity(), stamp)
                }
                ProgramTrace::Answered(status) => wave.close_program_approval(observer, status, stamp),
            };
            observations.append(&mut actions.map_err(observation_fault)?);
        }
        self.park_program(id, output, observations)
    }

    fn ensure_program_ready(&self) -> Result<(), WireFault> {
        if self.program.is_some() || self.paused() {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        Ok(())
    }

    fn park_program(&mut self, id: EffectId, output: String, observations: Vec<Action>) -> Result<String, WireFault> {
        if observations.is_empty() {
            return Ok(output);
        }
        self.program = Some(Pending { id, output });
        encode(&Publication {
            kind: "observe",
            observations,
            forget_spans: Vec::new(),
        })
    }

    pub(in crate::run_engine::session) fn program_observed(
        &mut self,
        id: EffectId,
        input: &str,
    ) -> Result<String, WireFault> {
        if self.program.as_ref().is_none_or(|pending| pending.id != id) {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        let receipt: Receipt = decode(input)?;
        let (observations, forget_spans) = self
            .wave
            .receive(&mut self.observer, receipt.observation, &receipt.stamp)
            .map_err(observation_fault)?;
        if observations.is_empty() {
            let output = self
                .program
                .take()
                .ok_or(WireFault::Run(Fault::CompletionOrder))?
                .output;
            if forget_spans.is_empty() {
                return Ok(output);
            }
            return encode(&Released {
                kind: "observed",
                forget_spans,
                output: serde_json::value::RawValue::from_string(output).map_err(WireFault::Output)?,
            });
        }
        encode(&Publication {
            kind: "observe",
            observations,
            forget_spans,
        })
    }
}
