//! Public model answers may consist solely of media returned by a native tool.
use crate::model::Message;
use serde_json::Value;

impl super::AgentRun {
    /// Whether the user wrote again behind the latest reply.
    pub(super) fn asked_again(&self) -> bool {
        let behind = self
            .history
            .iter()
            .rev()
            .take_while(|message| message.role != "assistant");
        let source = |message: &Message| {
            message
                .extra
                .get("source")?
                .get("kind")?
                .as_str()
                .map(|kind| kind == "user")
        };
        behind.into_iter().any(|message| source(message) == Some(true))
    }
}

pub(super) fn has_image(message: &Message) -> bool {
    message.content.iter().any(|block| {
        block.kind == "image"
            || block.kind == "native-tool-call"
                && block
                    .fields
                    .get("content")
                    .and_then(Value::as_array)
                    .is_some_and(|content| {
                        content
                            .iter()
                            .any(|item| item.get("type").and_then(Value::as_str) == Some("image"))
                    })
    })
}
