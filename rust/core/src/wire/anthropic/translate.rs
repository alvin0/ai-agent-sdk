use crate::http::SseEvent;
use crate::model::{ModelErrorCode, WireError};
use crate::wire::codec::{FrameKey, frame, js_trim, malformed_frame, number, parse_value, put, string, tag};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

mod block;
mod error;
mod usage;

use block::{Kind, OpenBlock};
use usage::Usage;

pub struct Translator {
    display_name: String,
    routes: HashMap<FrameKey, usize>,
    entries: Vec<OpenBlock>,
    stop: Option<String>,
    last_thinking: Option<String>,
    usage: Usage,
    json_output: bool,
    saw_answer: bool,
    terminal: bool,
}

fn is_result(content: &Value) -> bool {
    string(content, "type") == Some("web_search_tool_result")
}

fn owns(block: &OpenBlock, result: &Value) -> bool {
    block.kind == Kind::Native && block.id.as_ref() == result.get("tool_use_id")
}

impl Translator {
    pub fn new(display_name: impl Into<String>, request: Option<&crate::model::ProtocolRequest>) -> Self {
        let json_output = request
            .and_then(|request| request.options.output_format.as_ref())
            .is_some_and(|format| format.kind == "json_schema");
        Self::with_json_output(display_name, json_output)
    }

    pub fn with_json_output(display_name: impl Into<String>, json_output: bool) -> Self {
        Self {
            display_name: display_name.into(),
            routes: HashMap::new(),
            entries: Vec::new(),
            stop: None,
            last_thinking: None,
            usage: Usage::default(),
            json_output,
            saw_answer: false,
            terminal: false,
        }
    }

    pub fn is_terminal(&self) -> bool {
        self.terminal
    }

    pub fn push(&mut self, frame_event: SseEvent) -> Result<Vec<Value>, WireError> {
        if self.terminal {
            return Ok(Vec::new());
        }
        let parsed = crate::wire::codec::event::parse(
            &frame_event.data,
            &["type", "message", "content_block", "delta", "index", "usage", "error"],
            &mut None,
            |kind, key, value| match (kind, key) {
                (Some("content_block_start"), "content_block") => {
                    Kind::from_wire(value) == Some(Kind::Native)
                        || is_result(value) && self.entries.iter().any(|entry| owns(entry, value))
                }
                (Some("content_block_delta"), "citation") => block::annotation(value).is_some(),
                _ => false,
            },
        );
        let event = frame(&frame_event.data, &self.display_name, parsed)?;
        match string(&event, "type") {
            Some("message_start") => {
                let message = event.get("message").and_then(Value::as_object).ok_or_else(|| {
                    malformed_frame(&self.display_name)
                        .with_cause("TypeError", "message_start.message must be an object")
                })?;
                Ok(self.usage.progress(message.get("usage")))
            }
            Some("content_block_start") => Ok(self.start(&event)),
            Some("content_block_delta") => Ok(self.delta(&event)),
            Some("content_block_stop") => Ok(self.close(&event)),
            Some("message_delta") => Ok(self.message_delta(&event)),
            Some("message_stop") => Ok(self.complete()),
            Some("error") => Err(error::stream_error(&event, &self.display_name)),
            _ => Ok(Vec::new()),
        }
    }

    pub fn finish(&mut self) -> Result<Vec<Value>, WireError> {
        if self.terminal && self.entries.is_empty() {
            return Err(WireError::new(
                ModelErrorCode::EmptyResponse,
                format!("{} returned a response with no content", self.display_name),
            ));
        }
        if self.terminal {
            return Ok(Vec::new());
        }
        Err(WireError::new(
            ModelErrorCode::StreamClosed,
            format!("{} stream ended before message_stop", self.display_name),
        ))
    }

    fn start(&mut self, event: &Value) -> Vec<Value> {
        let Some(content) = event.get("content_block") else {
            return Vec::new();
        };
        let index = event.get("index");
        if is_result(content) {
            return self.native_result(content, index);
        }
        let Some(block) = OpenBlock::new(content, index) else {
            return Vec::new();
        };
        let mut chunk = indexed("block-start", index);
        chunk.insert("blockType".into(), json!(block.kind.label()));
        let previous = FrameKey::from_value(index)
            .map(|key| self.routes.entry(key).or_insert(self.entries.len()))
            .and_then(|slot| self.entries.get_mut(*slot));
        if let Some(previous) = previous {
            *previous = block;
        } else {
            self.entries.push(block);
        }
        vec![Value::Object(chunk)]
    }

    fn native_result(&mut self, result: &Value, index: Option<&Value>) -> Vec<Value> {
        let owner = self.entries.iter_mut().find(|block| owns(block, result));
        let Some(owner) = owner else { return Vec::new() };
        owner.native_result = Some(result.clone());
        if owner.closed {
            return Vec::new();
        }
        owner.closed = true;
        let owner_index = owner.index.as_ref().filter(|index| !index.is_null()).or(index);
        vec![end(owner_index, owner.block())]
    }

    fn entry(&mut self, event: &Value) -> Option<&mut OpenBlock> {
        let key = FrameKey::from_value(event.get("index"))?;
        self.entries.get_mut(*self.routes.get(&key)?)
    }

    fn delta(&mut self, event: &Value) -> Vec<Value> {
        self.entry(event)
            .and_then(|block| block.delta(event.get("delta")?, event.get("index")))
            .into_iter()
            .collect()
    }

    fn close(&mut self, event: &Value) -> Vec<Value> {
        let Some(block) = self
            .entry(event)
            .filter(|block| !block.closed && block.kind != Kind::Native)
        else {
            return Vec::new();
        };
        block.closed = true;
        let value = block.block();
        match block.kind {
            Kind::Reasoning => self.last_thinking = Some(block.text.clone()),
            Kind::Text => self.saw_answer |= !block.text.is_empty(),
            Kind::Tool => self.saw_answer = true,
            Kind::Native => {}
        }
        vec![end(event.get("index"), value)]
    }

    fn message_delta(&mut self, event: &Value) -> Vec<Value> {
        self.stop = event
            .get("delta")
            .and_then(|delta| string(delta, "stop_reason"))
            .map(str::to_owned);
        self.usage.progress(event.get("usage"))
    }

    fn complete(&mut self) -> Vec<Value> {
        self.terminal = true;
        let mut chunks = Vec::new();
        for block in self
            .entries
            .iter_mut()
            .filter(|block| block.kind == Kind::Native && !block.closed)
        {
            chunks.push(end(block.index.as_ref(), block.block()));
            block.closed = true;
        }
        self.recover_json(&mut chunks);
        if let Some(usage) = self.usage.report() {
            chunks.push(json!({ "type": "usage", "usage": usage }));
        }
        if !self.entries.is_empty() {
            chunks.push(json!({ "type": "finish", "reason": finish_reason(self.stop.as_deref()) }));
        }
        chunks
    }

    fn recover_json(&self, chunks: &mut Vec<Value>) {
        if !self.json_output || self.saw_answer || self.stop.as_deref() != Some("end_turn") {
            return;
        }
        let Some(text) = self.last_thinking.as_deref().map(js_trim) else {
            return;
        };
        if !text.starts_with(['[', '{']) || parse_value(text).is_err() {
            return;
        }
        let index = self
            .entries
            .iter()
            .map(|block| block.index.as_ref().map_or(f64::NAN, number))
            .try_fold(-1.0_f64, |max, index| (!index.is_nan()).then(|| max.max(index)))
            .map_or(f64::NAN, |index| index + 1.0);
        chunks.extend([
            json!({ "type": "block-start", "index": index, "blockType": "text" }),
            json!({ "type": "text-delta", "index": index, "text": text }),
            json!({ "type": "block-end", "index": index, "block": { "type": "text", "text": text } }),
        ]);
    }
}

fn finish_reason(stop: Option<&str>) -> Value {
    match stop {
        Some("tool_use") => json!({ "kind": "tool-calls" }),
        Some("max_tokens") => json!({ "kind": "max-tokens" }),
        Some("refusal") => json!({
            "kind": "error",
            "failure": { "message": "the model refused to answer", "code": ModelErrorCode::InvalidRequest },
        }),
        _ => json!({ "kind": "stop" }),
    }
}

fn indexed(kind: &str, index: Option<&Value>) -> Map<String, Value> {
    let mut chunk = tag(kind);
    put(&mut chunk, "index", index);
    chunk
}

fn end(index: Option<&Value>, block: Value) -> Value {
    let mut chunk = indexed("block-end", index);
    chunk.insert("block".into(), block);
    Value::Object(chunk)
}
