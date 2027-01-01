use super::{delta_action, step_kind};
use crate::http::SseEvent;
use crate::model::{ModelErrorCode, WireError};
use crate::wire::codec::{FrameKey, block_end, frame, js_string, list, put, string, stringify, tag};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap};

mod step;
use step::OpenStep;

pub struct Translator {
    display_name: String,
    routes: HashMap<FrameKey, u64>,
    open: BTreeMap<u64, OpenStep>,
    next_index: u64,
    saw_tool_call: bool,
    terminal: bool,
}

impl Translator {
    pub fn new(display_name: impl Into<String>) -> Self {
        Self {
            display_name: display_name.into(),
            routes: HashMap::new(),
            open: BTreeMap::new(),
            next_index: 0,
            saw_tool_call: false,
            terminal: false,
        }
    }

    pub fn is_terminal(&self) -> bool {
        self.terminal
    }

    pub fn push(&mut self, frame_event: SseEvent) -> Result<Vec<Value>, WireError> {
        if self.terminal || frame_event.data == "[DONE]" {
            return Ok(Vec::new());
        }
        let mut initial = None;
        let parsed = crate::wire::codec::event::parse(
            &frame_event.data,
            &["event_type", "step", "index", "delta", "error", "interaction"],
            &mut initial,
            |_, key, entry| key == "annotations" && step::citation(entry),
        );
        let event = frame(&frame_event.data, &self.display_name, parsed)?;
        let kind = event.get("event_type").filter(|value| !value.is_null());
        match kind.map_or(frame_event.event.as_deref(), Value::as_str) {
            Some("step.start") => Ok(self.start(&event, initial)),
            Some("step.delta") => Ok(self.delta(&event)),
            Some("step.stop") => Ok(self.stop(&event)),
            Some("interaction.completed") => self.complete(&event),
            Some("error") => Err(self.stream_error(&event)),
            _ => Ok(Vec::new()),
        }
    }

    pub fn finish(&mut self) -> Result<Vec<Value>, WireError> {
        if self.terminal {
            return Ok(Vec::new());
        }
        Err(WireError::new(
            ModelErrorCode::StreamClosed,
            format!("{} stream ended before the interaction completed", self.display_name),
        ))
    }

    fn start(&mut self, event: &Value, initial: Option<String>) -> Vec<Value> {
        let (Some(index), Some(step)) = (event.get("index"), event.get("step")) else {
            return Vec::new();
        };
        let key = FrameKey::from_value(Some(index));
        if key.as_ref().is_some_and(|key| self.routes.contains_key(key)) {
            return Vec::new();
        }
        let index = self.next_index;
        self.next_index += 1;
        let Some(step) = OpenStep::new(step, index, initial) else {
            return Vec::new();
        };
        let chunks = step.initial_chunks();
        self.saw_tool_call |= step.kind == super::TOOL_CALL;
        self.open.insert(index, step);
        if let Some(key) = key {
            self.routes.insert(key, index);
        }
        chunks
    }

    fn delta(&mut self, event: &Value) -> Vec<Value> {
        let Some(index) = event
            .get("index")
            .and_then(|index| FrameKey::from_value(Some(index)))
            .and_then(|key| self.routes.get(&key))
        else {
            return Vec::new();
        };
        let Some(step) = self.open.get_mut(index) else {
            return Vec::new();
        };
        event
            .get("delta")
            .and_then(|delta| step.delta(delta))
            .into_iter()
            .collect()
    }

    fn stop(&mut self, event: &Value) -> Vec<Value> {
        let Some(index) = event
            .get("index")
            .and_then(|index| FrameKey::from_value(Some(index)))
            .and_then(|key| self.routes.remove(&key))
        else {
            return Vec::new();
        };
        self.open
            .remove(&index)
            .map(|step| block_end(&json!(index), step.block()))
            .into_iter()
            .collect()
    }

    fn complete(&mut self, event: &Value) -> Result<Vec<Value>, WireError> {
        let interaction = event.get("interaction").unwrap_or(&Value::Null);
        let status = string(interaction, "status").unwrap_or_default();
        let finish = super::finish_reason(status, self.saw_tool_call);
        let kind = match finish {
            1 | 2 => {
                return Err(WireError::new(
                    ModelErrorCode::Server,
                    format!("{} interaction {status}", self.display_name),
                ));
            }
            3 => "tool-calls",
            4 => "max-tokens",
            _ => "stop",
        };
        self.terminal = true;
        self.routes.clear();
        let mut chunks = std::mem::take(&mut self.open)
            .into_iter()
            .map(|(index, step)| block_end(&json!(index), step.block()))
            .collect::<Vec<_>>();
        if let Some(usage) = interaction.get("usage").and_then(usage) {
            chunks.push(json!({ "type": "usage", "usage": usage }));
        }
        chunks.push(json!({ "type": "finish", "reason": { "kind": kind } }));
        Ok(chunks)
    }

    fn stream_error(&self, event: &Value) -> WireError {
        let error = event.get("error").unwrap_or(&Value::Null);
        let message = error.get("message").filter(|value| !value.is_null()).map_or_else(
            || format!("{} reported a streaming error", self.display_name),
            js_string,
        );
        let detail = format!(
            "{} {message}",
            error
                .get("code")
                .filter(|value| !value.is_null())
                .map_or_else(String::new, js_string)
        )
        .to_lowercase();
        let code = if contains(&detail, &["context", "token limit", "too many tokens"]) {
            ModelErrorCode::ContextWindowExceeded
        } else if contains(&detail, &["quota", "resource_exhausted"]) {
            ModelErrorCode::Quota
        } else if contains(&detail, &["invalid_argument", "bad request"]) {
            ModelErrorCode::InvalidRequest
        } else if contains(&detail, &["rate", "too many requests"]) {
            ModelErrorCode::RateLimit
        } else {
            ModelErrorCode::Server
        };
        WireError::new(code, message)
    }
}

fn contains(detail: &str, candidates: &[&str]) -> bool {
    candidates.iter().any(|candidate| detail.contains(candidate))
}

fn usage(source: &Value) -> Option<Value> {
    let input = source.get("total_input_tokens");
    let visible = source.get("total_output_tokens");
    let cached = source.get("total_cached_tokens");
    let reasoning = source.get("total_thought_tokens");
    let total = source.get("total_tokens");
    if [input, visible, cached, reasoning, total]
        .iter()
        .all(|value| value.is_none())
    {
        return None;
    }

    let output = match (visible.and_then(Value::as_f64), reasoning.and_then(Value::as_f64)) {
        (Some(visible), Some(reasoning)) => Some(json!(visible + reasoning)),
        _ => visible.cloned(),
    };
    let input = match (input.and_then(Value::as_f64), cached) {
        (Some(input), None) => Some(json!(input)),
        (Some(input), Some(cache)) if cache.is_number() => Some(json!(input - cache.as_f64().unwrap_or_default())),
        _ => input.cloned(),
    };
    let mut wire = Map::new();
    put(&mut wire, "outputTokens", output.as_ref());
    put(&mut wire, "totalTokens", total);
    put(
        &mut wire,
        "cacheReadTokens",
        cached.filter(|value| value.as_f64() != Some(0.0)),
    );
    put(
        &mut wire,
        "reasoningTokens",
        reasoning.filter(|value| value.as_f64() != Some(0.0)),
    );
    put(&mut wire, "inputTokens", input.as_ref());
    Some(Value::Object(wire))
}
