//! Hold the pending prompt and lifecycle receipt across callback waves.
use super::{
    Decision, Event, Resolution,
    dispatch::{self, Registry, Reply, Wave},
    prompts::{StoredPrompt, replace_prompt},
    session::{self, Intent, Prepare, Session},
};
use crate::{
    model::Message,
    run_engine::{EffectId, Reason},
};
use serde::Serialize;
use serde_json::Value;
use std::collections::VecDeque;

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub(super) enum Payload {
    Notification {
        notification_type: &'static str,
        message: String,
    },
    StopFailure {
        reason: Reason,
        /// The error itself has no code.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        uncoded: bool,
    },
    Stop {
        reason: Reason,
        last_assistant_message: String,
        stop_hook_active: bool,
    },
    Lifecycle {
        intent: Intent,
    },
    UserPromptSubmit {
        prompt: String,
        message: Box<Message>,
    },
}

#[derive(Debug, Eq, PartialEq)]
pub(in crate::run_engine) enum Fault {
    Lifecycle(session::Fault),
    Registry(dispatch::Fault),
    ReceiptOrder,
    PromptBlocked(String),
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    wave: Wave,
    payload: Payload,
}

enum Command {
    Prepare,
    Prompt,
    StoredPrompt(StoredPrompt),
}

struct Pending {
    effect: EffectId,
    command: Command,
    request: Wave,
}

#[derive(Default)]
pub(in crate::run_engine) struct Delivery {
    pub(in crate::run_engine) system_messages: Vec<(Event, String)>,
    pub(in crate::run_engine) additional_context: Vec<String>,
    /// How the hooks of each event ended.
    pub(in crate::run_engine) handled: Vec<Vec<super::Record>>,
    pub(in crate::run_engine) prompt_waves: usize,
    stored: Vec<StoredPrompt>,
    pub(in crate::run_engine) rewritten: bool,
    pub(in crate::run_engine) conversation_id: String,
}

impl Delivery {
    pub(in crate::run_engine) fn append(&mut self, event: Event, result: Resolution) {
        self.system_messages.extend(
            result
                .system
                .into_iter()
                .filter(|s| !s.is_empty())
                .map(|text| (event, text)),
        );
        self.additional_context
            .extend(result.context.into_iter().filter(|s| !s.is_empty()));
        if event == Event::UserPromptSubmit && !result.handled.is_empty() {
            self.prompt_waves += 1;
        }
        self.handled.push(result.handled);
    }
}

pub(in crate::run_engine) struct Admission {
    preparation: Prepare,
    prompt: Option<Message>,
    inspect_prompt: bool,
    stored: Option<VecDeque<StoredPrompt>>,
    pending: Option<Pending>,
    pub(in crate::run_engine) delivery: Delivery,
    /// The skills load before the first prompt.
    prompted: bool,
}

impl Request {
    pub(super) fn typed(self) -> (Wave, Payload) {
        (self.wave, self.payload)
    }

    pub(super) fn notification(wave: Wave, notification_type: &'static str, message: String) -> Self {
        Self {
            wave,
            payload: Payload::Notification {
                notification_type,
                message,
            },
        }
    }

    pub(super) fn failure(wave: Wave, reason: Reason, uncoded: bool) -> Self {
        Self {
            wave,
            payload: Payload::StopFailure { reason, uncoded },
        }
    }

    /// The hook runs also when the run was cut off.
    pub(in crate::run_engine) const fn survives_abort(&self) -> bool {
        matches!(self.wave.event, Event::SubagentStop | Event::SessionEnd)
            && !matches!(
                self.payload,
                Payload::Lifecycle {
                    intent: Intent::End {
                        reason: session::End::Error
                    }
                }
            )
    }

    pub(in crate::run_engine) const fn owns_turn_deadline(&self) -> bool {
        matches!(self.payload, Payload::Stop { .. } | Payload::UserPromptSubmit { .. })
    }

    pub(super) fn for_stop(wave: Wave, reason: Reason, last_assistant_message: String, stop_hook_active: bool) -> Self {
        Self {
            wave,
            payload: Payload::Stop {
                reason,
                last_assistant_message,
                stop_hook_active,
            },
        }
    }

    pub(in crate::run_engine) fn for_intent(wave: Wave, intent: Intent) -> Self {
        Self {
            wave,
            payload: Payload::Lifecycle { intent },
        }
    }

    pub(super) fn for_prompt(wave: Wave, message: &Message) -> Self {
        Self {
            wave,
            payload: Admission::prompt_payload(message),
        }
    }
}

impl Admission {
    pub(in crate::run_engine) fn new(preparation: Prepare, prompt: Option<Message>) -> Self {
        Self {
            preparation,
            inspect_prompt: prompt.as_ref().is_some_and(crate::run_engine::history_log::human_input),
            prompt,
            stored: None,
            pending: None,
            delivery: Delivery::default(),
            prompted: false,
        }
    }

    pub(in crate::run_engine) fn next(
        &mut self,
        session: &mut Session,
        registry: &Registry,
        (effect, stored): (EffectId, impl FnOnce() -> VecDeque<StoredPrompt>),
    ) -> Result<Option<Request>, Fault> {
        if self.pending.is_some() {
            return Err(Fault::ReceiptOrder);
        }
        while let Some(intent) = self.preparation.next().map_err(Fault::Lifecycle)? {
            let event = intent.event();
            if let Some(wave) = registry.wave(event, intent.subject()) {
                let payload = prepare_payload(intent.clone(), self.prompt.as_ref());
                return Ok(Some(self.issue(effect, Command::Prepare, Request { wave, payload })));
            }
            self.preparation
                .settle(session, &Resolution::default())
                .map_err(Fault::Lifecycle)?;
        }
        let Some(wave) = registry.wave(Event::UserPromptSubmit, None) else {
            return Ok(None);
        };
        let waiting = self.stored.get_or_insert_with(stored);
        if let Some(stored) = waiting.pop_front() {
            let payload = Self::prompt_payload(&stored.message);
            return Ok(Some(self.issue(
                effect,
                Command::StoredPrompt(stored),
                Request { wave, payload },
            )));
        }
        if std::mem::take(&mut self.inspect_prompt)
            && let Some(message) = self.prompt.as_ref()
        {
            let payload = Self::prompt_payload(message);
            return Ok(Some(self.issue(effect, Command::Prompt, Request { wave, payload })));
        }
        Ok(None)
    }

    pub(in crate::run_engine) fn preparing(&self) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|call| matches!(call.command, Command::Prepare))
    }

    pub(in crate::run_engine) fn starting_worker(&self) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|call| call.request.event == Event::SubagentStart)
    }

    /// Close an admission that starts no turn. Returns what its hooks did, also those that an
    /// abort cut off, and whether the run had come to its prompt.
    pub(in crate::run_engine) fn close(mut self, registry: &Registry) -> (Delivery, bool) {
        if let Some(pending) = self.pending {
            self.delivery.handled.push(registry.cut_off(&pending.request));
        }
        (self.delivery, self.prompted)
    }

    pub(in crate::run_engine) fn settle(
        &mut self,
        session: &mut Session,
        registry: &Registry,
        (effect, reply): (EffectId, Reply),
    ) -> Result<(), Fault> {
        let pending = self.pending.take().ok_or(Fault::ReceiptOrder)?;
        if pending.effect != effect {
            self.pending = Some(pending);
            return Err(Fault::ReceiptOrder);
        }
        let event = pending.request.event;
        let (mut result, _) = registry.settle(pending.request, reply).map_err(Fault::Registry)?;
        let transition = match pending.command {
            Command::Prepare => self.preparation.settle(session, &result).map_err(Fault::Lifecycle),
            Command::Prompt => {
                let rewritten = Self::rewrite_prompt(self.prompt.as_mut(), &mut result);
                rewritten.map(|rewritten| self.delivery.rewritten = rewritten)
            }
            Command::StoredPrompt(mut prompt) => {
                let message = std::sync::Arc::make_mut(&mut prompt.message);
                let rewritten = Self::rewrite_prompt(Some(message), &mut result);
                rewritten.map(|rewritten| {
                    prompt.rewritten = rewritten;
                    self.delivery.stored.push(prompt);
                })
            }
        };
        self.delivery.append(event, result);
        transition
    }

    pub(in crate::run_engine) fn take_messages(&mut self) -> Vec<(Event, String)> {
        std::mem::take(&mut self.delivery.system_messages)
    }

    pub(in crate::run_engine) fn take_stored(&mut self) -> Vec<StoredPrompt> {
        std::mem::take(&mut self.delivery.stored)
    }

    pub(in crate::run_engine) fn finish(self) -> (Option<Message>, Delivery) {
        (self.prompt, self.delivery)
    }

    fn issue(&mut self, effect: EffectId, command: Command, request: Request) -> Request {
        self.prompted = !matches!(command, Command::Prepare);
        self.pending = Some(Pending {
            effect,
            command,
            request: request.wave.clone(),
        });
        request
    }

    fn prompt_payload(message: &Message) -> Payload {
        Payload::UserPromptSubmit {
            prompt: prompt_text(message),
            message: Box::new(message.clone()),
        }
    }

    pub(super) fn rewrite_prompt(message: Option<&mut Message>, result: &mut Resolution) -> Result<bool, Fault> {
        if let Some(reason) = result.stop.take() {
            return Err(Fault::PromptBlocked(reason));
        }
        if let Some((Decision::Block, reason)) = result.decision.take() {
            return Err(Fault::PromptBlocked(
                reason.unwrap_or_else(|| "user prompt blocked by hook".to_owned()),
            ));
        }
        if let Some((message, prompt)) = message.zip(result.prompt.take()) {
            replace_prompt(message, prompt);
            return Ok(true);
        }
        Ok(false)
    }
}

fn prepare_payload(mut intent: Intent, prompt: Option<&Message>) -> Payload {
    if let Intent::SubagentStart { worker } = &mut intent
        && let Some(message) = prompt
    {
        worker.task = Some(prompt_text(message));
    }
    Payload::Lifecycle { intent }
}

fn prompt_text(message: &Message) -> String {
    message
        .content
        .iter()
        .filter(|block| block.kind == "text")
        .filter_map(|block| block.fields.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests;
