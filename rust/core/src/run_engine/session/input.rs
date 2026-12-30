use super::{JsonSession, RunEvents, Stamp, Start, WireFault};
use crate::{
    history::content::validate_message,
    model::{ContentBlock, ExtraFields, Message},
    run_engine::{
        Fault, ModelFailure, Step,
        report::{Ledger, OperationTally},
    },
};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use std::sync::Arc;

const NO_USER_MESSAGE: &str = "agent input message must have role user";

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Input {
    Text(String),
    Message(Box<Message>),
    Other(Value),
    #[serde(skip_deserializing)]
    Captured(Arc<Message>),
    /// Why the value cannot start a run.
    #[serde(skip_deserializing)]
    Refused(String),
}

/// `null` is a value of the caller. Only a missing field means no input.
pub(super) fn present<'de, D: Deserializer<'de>>(decoder: D) -> Result<Option<Input>, D::Error> {
    Input::deserialize(decoder).map(Some)
}

impl Input {
    /// The message becomes this `entry` of the history.
    pub(super) fn into_message(self, run_id: &str, entry: usize) -> Result<Arc<Message>, Fault> {
        match self {
            Self::Text(text) => Ok(input_message(text, run_id).into()),
            Self::Message(message) if message.role == "user" => {
                let value = serde_json::to_value(&message).map_err(|_| Fault::InvalidInputMessage)?;
                check_entry(&value, entry)?;
                Ok(message.into())
            }
            Self::Captured(message) => Ok(message),
            Self::Refused(message) => Err(Fault::InvalidHistoryContent { message }),
            Self::Other(value) if value.get("role").is_some_and(|role| role == "user") => {
                check_entry(&value, entry)?;
                Err(Fault::InvalidInputMessage)
            }
            Self::Message(_) | Self::Other(_) => Err(Fault::InvalidInputMessage),
        }
    }
}

fn check_entry(value: &Value, entry: usize) -> Result<(), Fault> {
    let path = format!("history entry {entry} user.message");
    validate_message(value, &path, &mut |_, _| Ok(())).map_err(|failure| Fault::InvalidHistoryContent {
        message: failure.message,
    })
}

impl Start {
    /// Check the input of the caller. A refused input stays in place.
    pub(super) fn admit_message(&mut self, entry: usize) -> bool {
        let Some(input) = self.input.take() else {
            return true;
        };
        let checked = match input.into_message(&self.run_id, entry) {
            Ok(message) => Input::Captured(message),
            Err(Fault::InvalidHistoryContent { message }) => Input::Refused(message),
            Err(_) => Input::Refused(NO_USER_MESSAGE.into()),
        };
        let admitted = matches!(checked, Input::Captured(_));
        self.input = Some(checked);
        admitted
    }
}

impl JsonSession {
    /// Open a run. A refused run ends before its first effect, so that the
    /// caller gets the report of a failed run.
    pub(super) fn open_run(&mut self, mut input: Start, queue: Option<RunEvents>) -> Result<(Step, Stamp), WireFault> {
        let Some(failure) = self.refused_start(&mut input) else {
            return self.start_run_step(input, queue);
        };
        input.input = None;
        let delivery = input.lifecycle_delivery.as_ref();
        let mut hooks = OperationTally::default();
        for hook in delivery.iter().flat_map(|delivery| delivery.handled.iter().flatten()) {
            hooks.record(hook.ended.status);
        }
        let (mut opened, stamp) = self.start_run_step(input, queue)?;
        let said = opened.opening_events;
        opened.events.truncate(said);
        self.refuse_run(failure, (hooks, opened.events), stamp)
    }

    /// Why a run cannot start: its input is no user message, or its ledger has
    /// no room for a run.
    fn refused_start(&self, input: &mut Start) -> Option<ModelFailure> {
        if input.admit_message(self.log.next_entry()) {
            let mut ledger = Ledger::new(self.config.ledger_limits);
            ledger.check_size(0);
            return ledger.take_refusal().map(ModelFailure::over_ledger);
        }
        let message = match input.input.take() {
            Some(Input::Refused(message)) => message,
            _ => NO_USER_MESSAGE.into(),
        };
        Some(ModelFailure::refused_input(message))
    }
}

fn input_message(input: String, run_id: &str) -> Message {
    Message::user_text(prompt_id(run_id), input)
}

pub(super) fn prompt_id(run_id: &str) -> String {
    crate::run_engine::trace::message_id(b"agent-sdk user input\0", run_id.as_bytes(), 0)
}

impl Message {
    /// Create an identified text message from a person for history or future input.
    pub fn user_text(id: impl Into<String>, input: impl Into<String>) -> Self {
        let input = input.into();
        let id = id.into();
        Self {
            role: "user".into(),
            content: vec![ContentBlock {
                kind: "text".into(),
                fields: ExtraFields::from_iter([("text".into(), Value::String(input))]),
            }],
            extra: ExtraFields::from_iter([
                ("id".into(), Value::String(id)),
                ("source".into(), json!({"kind": "user"})),
            ]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::JsonSession;
    use serde_json::{Value, json};

    #[test]
    fn a_wrong_input_ends_its_run_and_not_the_session() -> Result<(), Box<dyn std::error::Error>> {
        let at = "2026-01-01T00:00:00Z";
        let mut session = JsonSession::new(
            &json!({"provider":"offline","model":"gpt-6-luna","maxParallel":2,"tools":[],"initializedAt":at})
                .to_string(),
        )?;
        let mut start = |input: Value| {
            session.start(
                &json!({
                    "input":input,"runId":"run","traceId":"0123456789abcdef0123456789abcdef",
                    "stamp":{"at":at,"monotonicMs":1},
                })
                .to_string(),
            )
        };
        let content = json!([{"type":"text","text":"question"}]);
        let role = "agent input message must have role user";
        let message = json!({"role":"user","content":content,"source":{"kind":"user"}});
        for (input, expected) in [
            (json!(null), role),
            (json!(5), role),
            (json!({"role":"assistant","content":content}), role),
            (message, "history entry 1 user.message.id must be a non-empty string"),
        ] {
            let ended: Value = serde_json::from_str(&start(input)?)?;
            assert_eq!(ended.pointer("/failure/kind"), Some(&json!("invalid-reply")), "{ended}");
            assert_eq!(ended.pointer("/failure/message"), Some(&json!(expected)));
            assert!(ended.get("response").is_some());
        }
        let begun: Value = serde_json::from_str(&start(json!("question"))?)?;
        assert!(begun.get("response").is_none());
        Ok(())
    }
}
