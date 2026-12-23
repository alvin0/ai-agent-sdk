use crate::{
    history::content::validate_message,
    model::{ContentBlock, ExtraFields, Message},
    run_engine::Fault,
};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Input {
    Text(String),
    Message(Box<Message>),
    #[serde(skip_deserializing)]
    Captured(std::sync::Arc<Message>),
}

impl Input {
    pub(super) fn into_message(self, run_id: &str) -> Result<std::sync::Arc<Message>, Fault> {
        match self {
            Self::Text(text) => Ok(input_message(text, run_id).into()),
            Self::Message(message) if message.role == "user" => {
                let value = serde_json::to_value(&message).map_err(|_| Fault::InvalidInputMessage)?;
                validate_message(&value, "agent input", &mut |_, _| Ok(())).map_err(|failure| {
                    Fault::InvalidHistoryContent {
                        message: failure.message,
                    }
                })?;
                Ok(message.into())
            }
            Self::Captured(message) => Ok(message),
            Self::Message(_) => Err(Fault::InvalidInputMessage),
        }
    }
}

fn input_message(input: String, run_id: &str) -> Message {
    let id = crate::run_engine::trace::message_id(b"agent-sdk user input\0", run_id.as_bytes(), 0);
    Message {
        role: "user".into(),
        content: vec![ContentBlock {
            kind: "text".into(),
            fields: ExtraFields::from_iter([("text".into(), json!(input))]),
        }],
        extra: ExtraFields::from_iter([("id".into(), json!(id)), ("source".into(), json!({"kind": "user"}))]),
    }
}
