use crate::{
    agent_loop::preview::{PREVIEW_MESSAGES, PreviewPart, clip, content_preview},
    model::{ContentBlock, Message, ToolChoice},
};
use serde::Serialize;
use serde_json::Value;

pub(super) struct RequestTrace<'a> {
    pub(super) system: Option<&'a str>,
    pub(super) tools: &'a [String],
    pub(super) messages: &'a super::Messages,
    pub(super) tool_choice: Option<&'a ToolChoice>,
}

/// Checkpoints may suspend between capture and delivery. Only the bounded
/// preview is retained and no intermediate object map is constructed.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Summary {
    message_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_message_id: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    system: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    earlier_messages_omitted: Option<usize>,
    messages: Vec<Preview>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_choice: Option<ToolChoice>,
}

#[derive(Serialize)]
struct Preview {
    role: String,
    producer: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(rename = "toolCalls", skip_serializing_if = "Vec::is_empty")]
    calls: Vec<String>,
}

impl RequestTrace<'_> {
    pub(super) fn summary(&self) -> Summary {
        let count = self.messages.projected_len();
        let limit = usize::try_from(PREVIEW_MESSAGES).unwrap_or(usize::MAX);
        let dropped = count.saturating_sub(limit);
        Summary {
            message_count: count,
            last_message_id: self
                .messages
                .projected()
                .next_back()
                .and_then(|m| m.extra.get("id"))
                .filter(|id| !id.is_null())
                .cloned(),
            system: self.system.map(clip),
            tools: self.tools.to_vec(),
            earlier_messages_omitted: (dropped != 0).then_some(dropped),
            messages: self
                .messages
                .projected()
                .skip(dropped)
                .map(|row| preview(row))
                .collect(),
            tool_choice: self.tool_choice.cloned(),
        }
    }
}

fn preview(message: &Message) -> Preview {
    let (text, calls) = content_preview(message.content.iter().map(block_preview));
    Preview {
        role: message.role.clone(),
        producer: message
            .extra
            .get("source")
            .and_then(|source| source.get("kind"))
            .cloned(),
        text,
        calls,
    }
}

fn block_preview(block: &ContentBlock) -> PreviewPart<'_> {
    let text = |field| block.fields.get(field).and_then(Value::as_str);
    match block.kind.as_str() {
        "text" | "reasoning" => PreviewPart::Text(text("text").unwrap_or_default().into()),
        "tool-call" => PreviewPart::Call {
            name: text("name").unwrap_or("undefined"),
            arguments: text("arguments").unwrap_or_default(),
        },
        "tool-result" => PreviewPart::Text(result_text(block)),
        kind => PreviewPart::Other(kind),
    }
}

fn result_text(block: &ContentBlock) -> std::borrow::Cow<'_, str> {
    let mut texts = block
        .fields
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|part| part.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|part| part.get("text").and_then(Value::as_str))
        .peekable();
    let first = texts.next().unwrap_or_default();
    if texts.peek().is_none() {
        return first.into();
    }
    std::iter::once(first).chain(texts).collect::<String>().into()
}
