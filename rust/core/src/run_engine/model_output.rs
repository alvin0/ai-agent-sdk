//! Public model answers may consist solely of media returned by a native tool.
use crate::model::Message;
use serde_json::Value;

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
