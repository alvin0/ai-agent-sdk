mod packet;
mod usage;

use self::usage::{Usage, map_usage};
use super::think::SegmentKind;
use super::{ChatFinish, ChatStreamPolicy, PROTOCOL_ID, WireError, nonempty, parse_wire, put, trim_js};
use crate::{http::SseEvent, model::ModelErrorCode, wire::codec::syntax};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamOptions {
    pub json_output: Option<bool>,
    pub think_tags: Option<bool>,
    pub model: Option<String>,
}

/// A single frame can emit chunks before detecting a late tool validation error.
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Translation {
    pub chunks: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<WireError>,
    /// Reparse only on the JavaScript error path to reproduce engine-specific syntax diagnostics.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub syntax_input: Option<String>,
}

struct OpenText {
    index: f64,
    content: String,
}

struct OpenTool {
    wire_index: f64,
    index: f64,
    id: Option<String>,
    name: Option<String>,
    args: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Completion {
    pub chunks: Vec<Value>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub nan_input_tokens: bool,
}

pub struct Translator {
    display_name: String,
    options: StreamOptions,
    policy: ChatStreamPolicy,
    think: Option<super::think::Splitter>,
    tools: HashMap<u64, OpenTool>,
    text: Option<OpenText>,
    reasoning: Option<OpenText>,
    reasoning_field: Option<&'static str>,
    usage: Option<Usage>,
}

impl Translator {
    pub fn new(display_name: impl Into<String>, options: StreamOptions) -> Self {
        Self {
            display_name: display_name.into(),
            think: (options.think_tags != Some(false)).then(super::think::Splitter::default),
            options,
            policy: ChatStreamPolicy::default(),
            tools: HashMap::new(),
            text: None,
            reasoning: None,
            reasoning_field: None,
            usage: None,
        }
    }

    pub fn push(&mut self, event: SseEvent) -> Translation {
        self.push_data(std::iter::once(event.data))
    }

    pub(super) fn push_data(&mut self, frames: impl IntoIterator<Item = impl AsRef<str>>) -> Translation {
        let mut result = Translation::default();
        for frame in frames {
            self.push_frame(trim_js(frame.as_ref()), &mut result);
            if result.error.is_some() {
                break;
            }
        }
        result
    }

    fn push_frame(&mut self, data: &str, result: &mut Translation) {
        if data.is_empty() || data == "[DONE]" {
            return;
        }
        let chunk =
            match crate::wire::codec::event::parse(data, &["choices", "error", "usage"], &mut None, |_, _, _| false) {
                Ok(chunk) => chunk,
                Err(error) => {
                    result.error = Some(
                        self.malformed("the event data is not JSON")
                            .with_cause("SyntaxError", syntax::message(data, &error)),
                    );
                    result.syntax_input = Some(data.into());
                    return;
                }
            };
        if !chunk.is_object() {
            result.error = Some(self.malformed("the event data is not an object"));
            return;
        }
        if let Some(error) = chunk.get("error").filter(|error| !error.is_null()) {
            result.error = Some(super::stream_error(error, &self.display_name));
            return;
        }
        if let Some(usage) = chunk.get("usage").and_then(map_usage) {
            self.usage = Some(usage);
        }
        for choice in chunk.get("choices").and_then(Value::as_array).into_iter().flatten() {
            if (choice.is_object() || choice.is_array()) && self.policy.follow_choice(index_of(choice)) {
                self.process_choice(choice, result);
            }
        }
    }

    fn process_choice(&mut self, choice: &Value, result: &mut Translation) {
        let delta = choice.get("delta").unwrap_or(&Value::Null);
        if let Some(reasoning) = nonempty(delta.get("reasoning_content")) {
            self.emit_reasoning(reasoning, "reasoning_content", &mut result.chunks);
        } else if let Some(reasoning) = nonempty(delta.get("reasoning")) {
            self.emit_reasoning(reasoning, "reasoning", &mut result.chunks);
        }
        self.emit_content(delta, &mut result.chunks);
        for fragment in delta.get("tool_calls").and_then(Value::as_array).into_iter().flatten() {
            if fragment.is_object() || fragment.is_array() {
                self.absorb_tool(fragment);
            }
        }
        if let Some(reason) = choice.get("finish_reason").filter(|reason| !reason.is_null()) {
            self.policy.finish(reason.as_str().unwrap_or_default());
            self.close_blocks(result);
        }
    }

    fn emit_content(&mut self, delta: &Value, chunks: &mut Vec<Value>) {
        if let Some(content) = nonempty(delta.get("content")) {
            if let Some(think) = &mut self.think
                && !think.releases_text()
            {
                let segments = think.read(content, false);
                self.emit_segments(segments, chunks);
            } else {
                emit_text(&mut self.policy, &mut self.text, content, chunks);
            }
        } else if let Some(refusal) = nonempty(delta.get("refusal")) {
            self.flush_think(chunks);
            self.think = None;
            emit_text(&mut self.policy, &mut self.text, refusal, chunks);
        }
    }

    fn emit_segments(&mut self, segments: Vec<super::think::Segment>, chunks: &mut Vec<Value>) {
        for segment in segments {
            match segment.kind {
                SegmentKind::Reasoning => self.emit_reasoning(&segment.text, "think-tag", chunks),
                SegmentKind::Text => emit_text(&mut self.policy, &mut self.text, &segment.text, chunks),
            }
        }
    }

    fn flush_think(&mut self, chunks: &mut Vec<Value>) {
        if let Some(think) = &mut self.think {
            let segments = think.read("", true);
            self.emit_segments(segments, chunks);
        }
    }

    fn emit_reasoning(&mut self, text: &str, field: &'static str, chunks: &mut Vec<Value>) {
        self.reasoning_field.get_or_insert(field);
        let block = open_block(&mut self.policy, &mut self.reasoning, "reasoning", chunks);
        block.content.push_str(text);
        chunks.push(json!({"type":"reasoning-delta","index":block.index,"text":text,"kind":"content"}));
    }

    fn absorb_tool(&mut self, fragment: &Value) {
        let wire_index = index_of(fragment);
        let key = if wire_index == 0.0 { 0 } else { wire_index.to_bits() };
        let tool = self.tools.entry(key).or_insert_with(|| OpenTool {
            wire_index,
            index: self.policy.next_block(),
            id: None,
            name: None,
            args: String::new(),
        });
        if let Some(id) = nonempty(fragment.get("id")) {
            tool.id = Some(id.into());
        }
        if let Some(function) = fragment.get("function") {
            if let Some(name) = nonempty(function.get("name")) {
                tool.name = Some(name.into());
            }
            if let Some(args) = function.get("arguments").and_then(Value::as_str) {
                tool.args.push_str(args);
            }
        }
    }

    fn close_blocks(&mut self, result: &mut Translation) {
        let chunks = &mut result.chunks;
        self.flush_think(chunks);
        if let Some(reasoning) = &self.reasoning {
            let mut provider_state =
                json!({"protocol":PROTOCOL_ID,"field":self.reasoning_field.unwrap_or("reasoning_content")});
            if let Some(state) = provider_state.as_object_mut() {
                put(
                    state,
                    "model",
                    self.options.model.as_ref().map(|model| json!(model)).as_ref(),
                );
            }
            chunks.push(block_end(
                reasoning.index,
                json!({"type":"reasoning","text":reasoning.content,"kind":"content","providerState":provider_state}),
            ));
        }
        if let Some(text) = &self.text {
            chunks.push(block_end(text.index, json!({"type":"text","text":text.content})));
        } else if self.options.json_output == Some(true)
            && self.policy.finish_kind() == ChatFinish::Stop
            && self.tools.is_empty()
            && self.reasoning_field != Some("think-tag")
            && let Some(text) = self
                .reasoning
                .as_ref()
                .and_then(|reasoning| json_answer_from_reasoning(&reasoning.content))
        {
            let index = self.policy.next_block();
            chunks.push(block_start(index, "text"));
            chunks.push(json!({"type":"text-delta","index":index,"text":text}));
            chunks.push(block_end(index, json!({"type":"text","text":text})));
        }
        let tools = std::mem::take(&mut self.tools);
        if self.policy.finish_kind() == ChatFinish::ToolCalls {
            self.close_tools(tools.into_values().collect(), result);
        }
    }

    fn close_tools(&self, mut tools: Vec<OpenTool>, result: &mut Translation) {
        tools.sort_by(|left, right| {
            left.wire_index
                .partial_cmp(&right.wire_index)
                .unwrap_or(core::cmp::Ordering::Equal)
        });
        let mut chunks = Vec::new();
        for tool in tools {
            let (Some(id), Some(name)) = (tool.id, tool.name) else {
                result.error = Some(self.malformed(&format!(
                    "tool call at index {} never carried an id and a name",
                    super::number_text(tool.wire_index)
                )));
                return;
            };
            let args = if tool.args.is_empty() { "{}" } else { &tool.args };
            if let Err(error) = parse_wire::<serde::de::IgnoredAny>(args) {
                result.error = Some(
                    self.malformed(&format!(
                        "tool call \"{name}\" produced arguments that are not valid JSON"
                    ))
                    .with_cause("SyntaxError", syntax::message(args, &error)),
                );
                result.syntax_input = Some(args.into());
                return;
            }
            chunks.push(block_start(tool.index, "tool-call"));
            chunks.push(json!({"type":"tool-call-delta","index":tool.index,"id":id,"name":name,"argumentsDelta":args}));
            chunks.push(block_end(
                tool.index,
                json!({"type":"tool-call","id":id,"name":name,"arguments":args}),
            ));
        }
        result.chunks.extend(chunks);
    }

    fn malformed(&self, detail: &str) -> WireError {
        WireError::new(
            ModelErrorCode::MalformedResponse,
            format!("{} sent a malformed stream event: {detail}", self.display_name),
        )
    }

    /// Finalize after EOF so usage-only frames following the finish are retained.
    pub fn finish(&mut self) -> Result<Completion, WireError> {
        let reason = match self.policy.finish_kind() {
            ChatFinish::Pending => {
                return Err(WireError::new(
                    ModelErrorCode::StreamClosed,
                    format!("{} stream ended without a finish reason", self.display_name),
                ));
            }
            ChatFinish::ToolCalls => json!({"kind":"tool-calls"}),
            ChatFinish::Length => json!({"kind":"max-tokens"}),
            ChatFinish::ContentFilter => {
                json!({
                    "kind": "error",
                    "failure": {"message": "the endpoint filtered this response", "code": "INVALID_REQUEST"}
                })
            }
            ChatFinish::Stop | ChatFinish::Other => json!({"kind":"stop"}),
        };
        let mut chunks = Vec::with_capacity(2);
        let mut nan_input_tokens = false;
        if let Some(usage) = self.usage.take() {
            nan_input_tokens = usage.nan_input_tokens;
            chunks.push(json!({"type": "usage", "usage": usage.counters}));
        }
        let mut finish = Map::from_iter([("type".into(), json!("finish")), ("reason".into(), reason)]);
        if self.reasoning.is_some() {
            finish.insert("replayState".into(), json!({"response":{"protocol":PROTOCOL_ID}}));
        }
        chunks.push(Value::Object(finish));
        Ok(Completion {
            chunks,
            nan_input_tokens,
        })
    }
}

pub fn json_answer_from_reasoning(text: &str) -> Option<&str> {
    let text = trim_js(text);
    (text.starts_with(['[', '{']) && parse_wire::<serde::de::IgnoredAny>(text).is_ok()).then_some(text)
}

fn index_of(fragment: &Value) -> f64 {
    fragment
        .get("index")
        .and_then(Value::as_number)
        .map_or(0.0, super::number_value)
}

fn block_start(index: f64, kind: &str) -> Value {
    json!({"type":"block-start","index":index,"blockType":kind})
}

fn block_end(index: f64, block: Value) -> Value {
    json!({"type":"block-end","index":index,"block":block})
}

fn open_block<'a>(
    policy: &mut ChatStreamPolicy,
    block: &'a mut Option<OpenText>,
    kind: &str,
    chunks: &mut Vec<Value>,
) -> &'a mut OpenText {
    block.get_or_insert_with(|| {
        let index = policy.next_block();
        chunks.push(block_start(index, kind));
        OpenText {
            index,
            content: String::new(),
        }
    })
}

fn emit_text(policy: &mut ChatStreamPolicy, block: &mut Option<OpenText>, text: &str, chunks: &mut Vec<Value>) {
    let block = open_block(policy, block, "text", chunks);
    block.content.push_str(text);
    chunks.push(json!({"type":"text-delta","index":block.index,"text":text}));
}

impl StreamOptions {
    /// Apply the request's schema mode, retaining explicit controls when no format was requested.
    pub fn with_format(mut self, format: Option<&crate::model::OutputFormat>) -> Self {
        if let Some(format) = format {
            self.json_output = Some(format.kind == "json_schema");
        }
        self
    }
}
