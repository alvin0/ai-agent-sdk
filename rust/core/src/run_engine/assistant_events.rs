//! The assistant message and its content events share one finalized block sequence.
use super::{
    Event, ReasoningKind, TextPhase,
    protocol::{AssistantContent, ContentTiming},
};
use crate::model::Message;
use serde_json::Value;

pub(super) fn render(message: &std::sync::Arc<Message>, previous: &[String]) -> Vec<Event> {
    let previous = previous.to_vec();
    let calls: Vec<_> = message
        .content
        .iter()
        .filter(|block| block.kind == "tool-call")
        .filter_map(|block| block.fields.get("id").and_then(Value::as_str).map(str::to_owned))
        .collect();
    let timing = ContentTiming::classify(!calls.is_empty(), !previous.is_empty());
    let message_id = message.extra.get("id").and_then(Value::as_str).unwrap_or_default();
    message
        .content
        .iter()
        .enumerate()
        .filter_map(move |(index, block)| {
            if block.kind == "native-tool-call" {
                return Some(Event::AssistantNativeTool {
                    message_id: message_id.to_owned(),
                    call: block.clone(),
                });
            }
            let text = block.fields.get("text")?.as_str()?;
            if text.is_empty() {
                return None;
            }
            let body = || {
                Box::new(AssistantContent {
                    message_id: message_id.to_owned(),
                    text: super::text::Text::block(message, index),
                    timing,
                    tool_call_ids: calls.clone(),
                    after_tool_call_ids: previous.clone(),
                })
            };
            match block.kind.as_str() {
                "text" => {
                    let phase = match TextPhase::from_chunk(block.fields.get("phase")) {
                        TextPhase::Unknown if calls.is_empty() => TextPhase::FinalAnswer,
                        TextPhase::Unknown => TextPhase::Commentary,
                        phase => phase,
                    };
                    Some(Event::AssistantText { body: body(), phase })
                }
                "reasoning" => Some(Event::AssistantReasoning {
                    body: body(),
                    reasoning_kind: ReasoningKind::from_chunk(block.fields.get("kind")),
                }),
                _ => None,
            }
        })
        .collect()
}
