use super::{ResponsesError, ResponsesStream, WireError, js_string, string};
use crate::http::SseEvent;
use crate::model::{ModelErrorCode, OutputFormat, ProtocolRequest, ToolDefinition};
use serde_json::{Value, json};
use std::collections::HashMap;

mod items;
use crate::wire::codec::syntax;
mod terminal;

use items::{Item, ItemKind};
use terminal::{failed_error, usage};

/// Pull-based translation. A terminal event can produce usage followed by an
/// error. In that case push returns the usage and finish returns the error.
pub struct Translator {
    open: HashMap<String, Item>,
    flow: ResponsesStream,
    display_name: String,
    image_media_type: &'static str,
    last_reasoning: Option<String>,
    ended: bool,
    pending_error: Option<WireError>,
}

impl Translator {
    pub fn new(display_name: impl Into<String>, request: Option<&ProtocolRequest>) -> Self {
        let options = request.map(|request| &request.options);
        Self::with_controls(
            display_name,
            options.and_then(|options| options.output_format.as_ref()),
            options.and_then(|options| options.tools.as_deref()),
        )
    }

    pub(crate) fn with_controls(
        display_name: impl Into<String>,
        output_format: Option<&OutputFormat>,
        tools: Option<&[ToolDefinition]>,
    ) -> Self {
        let json_output = output_format.is_some_and(|format| format.kind == "json_schema");
        let image_tool = tools.and_then(|tools| {
            tools.iter().find(|tool| {
                tool.fields.get("type").and_then(Value::as_str) == Some("native") && tool.name == "image-generation"
            })
        });
        let image_media_type = match image_tool
            .and_then(|tool| tool.fields.get("format"))
            .and_then(Value::as_str)
        {
            Some("jpeg") => "image/jpeg",
            Some("webp") => "image/webp",
            _ => "image/png",
        };
        Self {
            open: HashMap::new(),
            flow: ResponsesStream::new(json_output),
            display_name: display_name.into(),
            image_media_type,
            last_reasoning: None,
            ended: false,
            pending_error: None,
        }
    }

    pub fn is_terminal(&self) -> bool {
        self.ended
    }

    pub fn push(&mut self, event: SseEvent) -> Result<Vec<Value>, WireError> {
        if self.ended {
            return self.finish();
        }
        let result = self.parse(&event.data).and_then(|event| self.translate(&event));
        if result.is_err() {
            self.ended = true;
        }
        result
    }

    pub fn finish(&mut self) -> Result<Vec<Value>, WireError> {
        if let Some(error) = self.pending_error.take() {
            return Err(error);
        }
        if self.ended {
            return Ok(Vec::new());
        }
        self.ended = true;
        Err(WireError::new(
            ModelErrorCode::StreamClosed,
            format!("{} stream ended before the response completed", self.display_name),
        ))
    }

    fn parse(&self, data: &str) -> Result<Value, WireError> {
        let malformed = || {
            WireError::new(
                ModelErrorCode::MalformedResponse,
                format!("{} sent a malformed stream event", self.display_name),
            )
        };
        let event = crate::wire::codec::event::parse(
            data,
            &[
                "type",
                "response",
                "code",
                "message",
                "item",
                "item_id",
                "delta",
                "summary_index",
                "content_index",
                "partial_image_b64",
                "partial_image_index",
            ],
            &mut None,
            |kind, key, item| {
                kind == Some("response.output_item.done")
                    && key == "item"
                    && item
                        .get("id")
                        .and_then(item_key)
                        .and_then(|id| self.open.get(&id))
                        .is_some_and(|open| matches!(open.kind, ItemKind::Native))
            },
        )
        .map_err(|error| malformed().with_cause("SyntaxError", syntax::message(data, &error)))?;
        if !event.is_object() {
            return Err(malformed().with_cause("TypeError", "stream event must be an object"));
        }
        Ok(event)
    }

    fn translate(&mut self, event: &Value) -> Result<Vec<Value>, WireError> {
        let chunks = match string(event, "type") {
            Some("response.output_item.added") => self.added(event)?,
            Some("response.output_item.done") => self.done(event)?,
            Some("response.completed") => return self.completed(event),
            Some(kind @ ("response.incomplete" | "response.failed")) => return self.unsuccessful(event, kind),
            Some("error") => {
                let inline = json!({ "error": { "code": event.get("code"), "message": event.get("message") } });
                return Err(failed_error(&inline, &self.display_name));
            }
            Some(kind) => self.delta(event, kind)?,
            None => None,
        };
        Ok(chunks.into_iter().collect())
    }

    fn added(&mut self, event: &Value) -> Result<Option<Value>, WireError> {
        let Some((item, id)) = identity(event) else {
            return Ok(None);
        };
        let Some(kind) = ItemKind::from_wire(string(item, "type")) else {
            return Ok(None);
        };
        let Some(key) = item_key(id) else { return Ok(None) };
        if self.open.contains_key(&key) {
            return Ok(None);
        }
        let index = self.flow.open(kind as u32).map_err(state_error)?;
        self.open.insert(key, Item::new(index, kind, item, id));
        Ok(Some(
            json!({ "type": "block-start", "index": index, "blockType": kind.block_type() }),
        ))
    }

    fn done(&mut self, event: &Value) -> Result<Option<Value>, WireError> {
        let Some((item, id)) = identity(event) else {
            return Ok(None);
        };
        let Some(entry) = item_key(id).and_then(|key| self.open.get(&key)) else {
            return Ok(None);
        };
        let block = entry
            .done(item, self.image_media_type, &self.flow)
            .map_err(state_error)?;
        match entry.kind {
            ItemKind::Text => self
                .flow
                .finish_text(string(&block, "text").is_some_and(|text| !text.is_empty())),
            ItemKind::Reasoning => self.last_reasoning = string(&block, "text").map(str::to_owned),
            _ => {}
        }
        Ok(Some(
            json!({ "type": "block-end", "index": entry.index, "block": block }),
        ))
    }

    fn delta(&mut self, event: &Value, kind: &str) -> Result<Option<Value>, WireError> {
        let Some(id) = event.get("item_id") else {
            return Ok(None);
        };
        let Some(entry) = item_key(id).and_then(|key| self.open.get_mut(&key)) else {
            return Ok(None);
        };
        if kind == "response.image_generation_call.partial_image" {
            return Ok(entry.partial_image(event, id, self.image_media_type));
        }
        let Some(delta) = event.get("delta") else {
            return Ok(None);
        };
        let chunk = match kind {
            "response.output_text.delta" => entry.text_delta(delta),
            "response.function_call_arguments.delta" => entry.tool_delta(delta),
            "response.reasoning_summary_text.delta" => entry
                .reasoning_delta(event, true, &mut self.flow)
                .map_err(state_error)?,
            "response.reasoning_text.delta" => entry
                .reasoning_delta(event, false, &mut self.flow)
                .map_err(state_error)?,
            _ => return Ok(None),
        };
        Ok(Some(chunk))
    }

    fn completed(&mut self, event: &Value) -> Result<Vec<Value>, WireError> {
        self.ended = true;
        let completion = self.flow.complete();
        let mut chunks = if completion & 2 != 0 {
            self.recover_json()?
        } else {
            Vec::new()
        };
        chunks.extend(event.get("response").and_then(usage));
        chunks.push(finish(if completion & 1 != 0 { "tool-calls" } else { "stop" }));
        Ok(chunks)
    }

    fn recover_json(&mut self) -> Result<Vec<Value>, WireError> {
        let Some(text) = self
            .last_reasoning
            .as_deref()
            .map(|text| text.trim_matches(js_whitespace))
        else {
            return Ok(Vec::new());
        };
        if !text.starts_with(['[', '{']) || serde_json::from_str::<Value>(&super::utf16::encode(text)).is_err() {
            return Ok(Vec::new());
        }
        let index = self.flow.recover_text().map_err(state_error)?;
        Ok(vec![
            json!({ "type": "block-start", "index": index, "blockType": "text" }),
            json!({ "type": "text-delta", "index": index, "text": text }),
            json!({ "type": "block-end", "index": index, "block": { "type": "text", "text": text } }),
        ])
    }

    fn unsuccessful(&mut self, event: &Value, kind: &str) -> Result<Vec<Value>, WireError> {
        self.ended = true;
        let response = event.get("response").unwrap_or(&Value::Null);
        let mut chunks: Vec<_> = usage(response).into_iter().collect();
        let error = if kind == "response.failed" {
            failed_error(response, &self.display_name)
        } else {
            let reason = response
                .get("incomplete_details")
                .and_then(|details| details.get("reason"));
            if reason.and_then(Value::as_str) == Some("max_output_tokens") {
                chunks.push(finish("max-tokens"));
                return Ok(chunks);
            }
            let why = reason
                .filter(|value| !value.is_null())
                .map_or_else(|| "unknown reason".into(), js_string);
            WireError::new(
                ModelErrorCode::Server,
                format!("{} returned an incomplete response ({why})", self.display_name),
            )
        };
        if chunks.is_empty() {
            return Err(error);
        }
        self.pending_error = Some(error);
        Ok(chunks)
    }
}

fn identity(event: &Value) -> Option<(&Value, &Value)> {
    let item = event.get("item")?;
    let id = item
        .get("id")
        .filter(|value| !value.is_null())
        .or_else(|| event.get("item_id"))?;
    Some((item, id))
}

fn item_key(id: &Value) -> Option<String> {
    match id {
        Value::Array(_) | Value::Object(_) => None,
        Value::Number(_) => id
            .as_f64()
            .map(|number| format!("n:{}", if number == 0.0 { 0.0 } else { number })),
        _ => Some(id.to_string()),
    }
}

fn finish(kind: &str) -> Value {
    json!({ "type": "finish", "reason": crate::model::FinishReason::new(kind) })
}

fn state_error(error: ResponsesError) -> WireError {
    WireError::new(ModelErrorCode::MalformedResponse, error.to_string())
}

fn js_whitespace(character: char) -> bool {
    matches!(character,
        '\u{0009}'..='\u{000d}' | ' ' | '\u{00a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}'
        | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}
