//! Omit inline generated images from a retained assistant row when it exceeds capacity.
use super::HistoryEvent;
use crate::{
    agent_loop::content::IMAGE_OMITTED_TEXT,
    model::{ContentBlock, ExtraFields},
};
use serde_json::{Value, json};

pub(super) fn omit(event: &mut HistoryEvent) -> bool {
    let HistoryEvent::Assistant {
        message,
        omitted_images,
        ..
    } = event
    else {
        return false;
    };
    let mut count = 0u32;
    for block in &mut std::sync::Arc::make_mut(message).content {
        if block.kind == "image" && inline(block.fields.get("source")) {
            *block = ContentBlock {
                kind: "text".into(),
                fields: ExtraFields::from_iter([
                    ("phase".into(), json!("commentary")),
                    ("text".into(), json!(IMAGE_OMITTED_TEXT)),
                ]),
            };
            count += 1;
        } else if block.kind == "native-tool-call"
            && let Some(content) = block.fields.get_mut("content").and_then(Value::as_array_mut)
        {
            content.retain(|block| {
                let remove = block.get("type").and_then(Value::as_str) == Some("image") && inline(block.get("source"));
                count += u32::from(remove);
                !remove
            });
        }
    }
    if count == 0 {
        return false;
    }
    *omitted_images = Some(omitted_images.unwrap_or_default().saturating_add(count));
    true
}

fn inline(source: Option<&Value>) -> bool {
    source.and_then(|source| source.get("kind")).and_then(Value::as_str) == Some("base64")
}
