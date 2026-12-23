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
enum Payload {
    Notification {
        notification_type: &'static str,
        message: String,
    },
    StopFailure {
        reason: Reason,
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
    pub(in crate::run_engine) failures: Vec<(super::HookId, String)>,
    stored: Vec<StoredPrompt>,
    pub(in crate::run_engine) rewritten: bool,
    pub(in crate::run_engine) conversation_id: String,
    pub(in crate::run_engine) successes: u64,
    pub(super) copy_failed: bool,
}

impl Delivery {
    pub(super) fn append(&mut self, event: Event, result: Resolution) {
        self.system_messages.extend(
            result
                .system
                .into_iter()
                .filter(|s| !s.is_empty())
                .map(|text| (event, text)),
        );
        self.additional_context
            .extend(result.context.into_iter().filter(|s| !s.is_empty()));
        self.failures.extend(result.errors);
        self.successes = self.successes.saturating_add(result.successes.len() as u64);
    }
}

pub(in crate::run_engine) struct Admission {
    preparation: Prepare,
    prompt: Option<Message>,
    inspect_prompt: bool,
    stored: Option<VecDeque<StoredPrompt>>,
    pending: Option<Pending>,
    delivery: Delivery,
}

impl Request {
    pub(super) fn notification(wave: Wave, notification_type: &'static str, message: String) -> Self {
        Self {
            wave,
            payload: Payload::Notification {
                notification_type,
                message,
            },
        }
    }

    pub(super) fn failure(wave: Wave, reason: Reason) -> Self {
        Self {
            wave,
            payload: Payload::StopFailure { reason },
        }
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
                let payload = Payload::Lifecycle { intent: intent.clone() };
                return Ok(Some(self.issue(effect, Command::Prepare, Request { wave, payload })));
            }
            self.preparation
                .settle(session, &Resolution::default())
                .map_err(Fault::Lifecycle)?;
        }
        let Some(wave) = registry.wave(Event::UserPromptSubmit, None) else {
            return Ok(None);
        };
        let waiting = self.stored.get_or_insert_with(VecDeque::new);
        if waiting.is_empty() {
            *waiting = stored();
        }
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

    pub(in crate::run_engine) fn background(
        &mut self,
        registry: &Registry,
        batch: super::dispatch::Background,
    ) -> Result<(), Fault> {
        registry.deliver(batch, &mut self.delivery).map_err(Fault::Registry)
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
                self.delivery.rewritten = Self::rewrite_prompt(self.prompt.as_mut(), &mut result)?;
                Ok(())
            }
            Command::StoredPrompt(mut prompt) => {
                prompt.rewritten =
                    Self::rewrite_prompt(Some(std::sync::Arc::make_mut(&mut prompt.message)), &mut result)?;
                self.delivery.stored.push(prompt);
                Ok(())
            }
        };
        self.delivery.append(event, result);
        transition
    }

    pub(in crate::run_engine) fn take_stored(&mut self) -> Vec<StoredPrompt> {
        std::mem::take(&mut self.delivery.stored)
    }

    pub(in crate::run_engine) fn finish(self) -> (Option<Message>, Delivery) {
        (self.prompt, self.delivery)
    }

    fn issue(&mut self, effect: EffectId, command: Command, request: Request) -> Request {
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
mod tests {
    use super::{Admission, Fault, Registry, Session, session};
    use crate::run_engine::EffectId;
    use serde_json::{Value, json};

    fn startup_registry() -> Result<Registry, Box<dyn std::error::Error>> {
        let combined = |id, event| {
            json!({
                "registration": { "id": id, "event": event, "onFailure": "block", "background": false },
            })
        };
        Registry::capture(serde_json::from_value(json!([
            combined(0, "SessionStart"),
            combined(1, "UserPromptSubmit")
        ]))?)
        .map_err(|fault| format!("{fault:?}").into())
    }

    fn reply(id: u32, output: Value) -> Result<super::Reply, serde_json::Error> {
        serde_json::from_value(json!({
            "receipts": [{ "id": id, "result": {"kind": "returned", "output": output} }],
        }))
    }

    #[test]
    fn startup_then_prompt_rewrite_preserves_the_surrounding_blocks() -> Result<(), Box<dyn std::error::Error>> {
        let registry = startup_registry()?;
        let prepare_message = |blocks| {
            serde_json::from_value(json!({
                "role": "user", "source": {"kind": "user"}, "content": blocks,
            }))
        };
        let text = |value| json!({ "type": "text", "text": value });
        let retained = json!({ "type": "image", "source": { "kind": "url", "url": "https://example.test/image" } });
        let original = vec![retained.clone(), text("old"), retained.clone(), text("more")];
        let mut session = Session::default();
        let prepare = session.prepare(
            session::Route {
                provider: "offline".into(),
                model: "gpt-6-luna".into(),
            },
            (None, false),
        );
        let mut admission = Admission::new(prepare, Some(prepare_message(original)?));
        let mut lane = |id| admission.next(&mut session, &registry, (EffectId(id), std::collections::VecDeque::new));
        let request = serde_json::to_value(lane(7).map_err(|fault| format!("{fault:?}"))?)?;
        assert_eq!(request.pointer("/payload/intent/source"), Some(&json!("startup")));
        assert!(matches!(lane(8), Err(Fault::ReceiptOrder)));
        assert!(matches!(
            admission.settle(&mut session, &registry, (EffectId(8), reply(0, json!({}))?)),
            Err(Fault::ReceiptOrder)
        ));
        admission
            .settle(
                &mut session,
                &registry,
                (EffectId(7), reply(0, json!({"additionalContext": "start context"}))?),
            )
            .map_err(|fault| format!("{fault:?}"))?;
        let request = serde_json::to_value(
            admission
                .next(&mut session, &registry, (EffectId(8), std::collections::VecDeque::new))
                .map_err(|fault| format!("{fault:?}"))?,
        )?;
        assert_eq!(request.pointer("/payload/prompt"), Some(&json!("old\nmore")));
        admission
            .settle(
                &mut session,
                &registry,
                (EffectId(8), reply(1, json!({"updatedPrompt": "new"}))?),
            )
            .map_err(|fault| format!("{fault:?}"))?;
        assert!(
            admission
                .next(&mut session, &registry, (EffectId(9), std::collections::VecDeque::new))
                .map_err(|fault| format!("{fault:?}"))?
                .is_none()
        );
        let (message, delivery) = admission.finish();
        assert_eq!(delivery.additional_context, ["start context"]);
        assert_eq!(
            serde_json::to_value(message)?.get("content"),
            Some(&Value::Array(vec![retained.clone(), text("new"), retained,]))
        );
        Ok(())
    }
}
