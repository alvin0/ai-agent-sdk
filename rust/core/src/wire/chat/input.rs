//! Project the wire inputs once, skipping metadata unused by Chat Completions.
use crate::model::{
    ContentBlock, ExtraFields, GenerateOptions, Message, OutputFormat, ProtocolRequest, ReasoningEffort, ToolChoice,
    ToolDefinition,
};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, value::RawValue};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Input {
    options: Options,
    #[serde(default)]
    text_slots: Vec<(usize, String, Option<Value>)>,
    #[serde(default, deserialize_with = "present")]
    max_tokens: Option<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Options {
    model: String,
    messages: Vec<Incoming>,
    #[serde(default, deserialize_with = "present")]
    system: Option<Value>,
    tools: Option<Vec<Tool>>,
    tool_choice: Option<ToolChoice>,
    output_format: Option<OutputFormat>,
    reasoning_effort: Option<ReasoningEffort>,
    #[serde(default, deserialize_with = "present")]
    temperature: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    top_p: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    stop: Option<Value>,
}

#[derive(Deserialize)]
struct Entry {
    role: String,
    content: Vec<Block>,
    #[serde(default, deserialize_with = "source")]
    source: Option<Source>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Block {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default, deserialize_with = "present")]
    text: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    source: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    detail: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    id: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    name: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    arguments: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    tool_call_id: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    content: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    provider_state: Option<Value>,
}

// Only the source discriminator and presence of replay state affect
// projection. Avoid materializing provider metadata and replay buffers.
#[derive(Default, Deserialize)]
struct Source {
    kind: Option<Value>,
    #[serde(rename = "replayState", default, deserialize_with = "replay")]
    replay: bool,
}

fn replay<'de, D: Deserializer<'de>>(decoder: D) -> Result<bool, D::Error> {
    serde::de::IgnoredAny::deserialize(decoder).map(|_| true)
}

fn source<'de, D: Deserializer<'de>>(decoder: D) -> Result<Option<Source>, D::Error> {
    let raw = <&RawValue>::deserialize(decoder)?;
    Ok(serde_json::from_str(raw.get()).ok())
}

impl Source {
    fn into_value(self) -> Value {
        let mut fields = serde_json::Map::new();
        if let Some(kind) = self.kind {
            fields.insert("kind".into(), kind);
        }
        if self.replay {
            fields.insert("replayState".into(), Value::Null);
        }
        Value::Object(fields)
    }
}

#[derive(Deserialize)]
struct Tool {
    name: String,
    #[serde(rename = "type", default, deserialize_with = "present")]
    kind: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    description: Option<Value>,
    parameters: Option<Box<RawValue>>,
}

fn present<'de, D: Deserializer<'de>>(decoder: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(decoder).map(Some)
}

fn extra<const N: usize>(fields: [(&str, Option<Value>); N]) -> ExtraFields {
    fields
        .into_iter()
        .filter_map(|(key, value)| value.map(|value| (key.into(), value)))
        .collect()
}

pub(super) struct Request {
    pub metadata: ProtocolRequest,
    pub schemas: Vec<Option<Box<RawValue>>>,
    pub messages: Vec<Incoming>,
}

#[derive(Deserialize)]
#[serde(from = "Entry")]
pub(super) enum Incoming {
    Text {
        assistant: bool,
        starts_turn: bool,
        text: String,
    },
    Slot {
        assistant: bool,
        starts_turn: bool,
        index: usize,
    },
    Blocks(Message),
}

impl Input {
    // Only the JS object binding accepts references. The body binding and
    // portable entry point must always return ordinary provider JSON.
    pub(super) fn project(mut self) -> serde_json::Result<Request> {
        if self.text_slots.is_empty() {
            return self.decode(true);
        }
        let mut messages = Vec::with_capacity(self.options.messages.len() + self.text_slots.len());
        let mut ordinary = self.options.messages.into_iter();
        for (index, (position, role, source)) in self.text_slots.into_iter().enumerate() {
            let count = position.saturating_sub(messages.len());
            messages.extend(ordinary.by_ref().take(count));
            if position != messages.len() || !matches!(role.as_str(), "assistant" | "user") {
                return Err(serde::de::Error::custom("Invalid text slot"));
            }
            messages.push(Incoming::Slot {
                index,
                assistant: role == "assistant",
                starts_turn: super::request::user_turn(&role, source.as_ref()),
            });
        }
        messages.extend(ordinary);
        self.options.messages = messages;
        self.text_slots = Vec::new();
        self.decode(true)
    }

    pub(super) fn decode(self, canonical: bool) -> serde_json::Result<Request> {
        let options = self.options;
        let mut schemas = Vec::new();
        let mut definitions = Vec::new();
        for tool in options.tools.into_iter().flatten() {
            let mut fields = extra([("type", tool.kind), ("description", tool.description)]);
            if canonical {
                schemas.push(tool.parameters);
            } else if let Some(parameters) = tool.parameters {
                fields.insert("parameters".into(), serde_json::from_str(parameters.get())?);
            }
            definitions.push(ToolDefinition {
                name: tool.name,
                fields,
            });
        }
        Ok(Request {
            schemas,
            messages: options.messages,
            metadata: ProtocolRequest {
                options: GenerateOptions {
                    model: options.model,
                    messages: Vec::new(),
                    system: options.system,
                    tools: Some(definitions),
                    tool_choice: options.tool_choice,
                    output_format: options.output_format,
                    reasoning_effort: options.reasoning_effort,
                    extra: extra([
                        ("temperature", options.temperature),
                        ("topP", options.top_p),
                        ("stop", options.stop),
                    ]),
                },
                max_tokens: self.max_tokens,
                extra: ExtraFields::new(),
            },
        })
    }
}

impl From<Entry> for Incoming {
    fn from(mut value: Entry) -> Self {
        // Collapse the common case while deserializing each array element. This
        // drops unused source metadata immediately and avoids two extension maps.
        if value.role != "system"
            && let [block] = value.content.as_mut_slice()
            && block.kind == "text"
            && let Some(Value::String(text)) = &mut block.text
        {
            return Self::Text {
                assistant: value.role == "assistant",
                starts_turn: super::request::user_turn(
                    &value.role,
                    value.source.as_ref().and_then(|s| s.kind.as_ref()),
                ),
                text: std::mem::take(text),
            };
        }
        Self::Blocks(Message {
            role: value.role,
            content: value.content.into_iter().map(Into::into).collect(),
            extra: extra([("source", value.source.map(Source::into_value))]),
        })
    }
}

impl From<Block> for ContentBlock {
    fn from(value: Block) -> Self {
        Self {
            kind: value.kind,
            fields: extra([
                ("text", value.text),
                ("source", value.source),
                ("detail", value.detail),
                ("id", value.id),
                ("name", value.name),
                ("arguments", value.arguments),
                ("toolCallId", value.tool_call_id),
                ("content", value.content),
                ("providerState", value.provider_state),
            ]),
        }
    }
}
