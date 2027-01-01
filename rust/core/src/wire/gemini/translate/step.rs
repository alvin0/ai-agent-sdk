use super::{delta_action, list, put, step_kind, string, stringify, tag};
use crate::wire::gemini::{REASONING, TEXT, TOOL_CALL};
use serde_json::{Value, json};

enum Arguments {
    Object(Value),
    Raw(String),
}

impl Arguments {
    fn into_text(self) -> String {
        match self {
            Self::Object(value) => stringify(&value),
            Self::Raw(value) => value,
        }
    }
}

pub(super) struct OpenStep {
    pub(super) kind: u32,
    index: u64,
    text: String,
    arguments: String,
    initial_arguments: Option<Arguments>,
    call_id: Value,
    name: Value,
    signature: Option<Value>,
    summary: Vec<Value>,
    annotations: Vec<Value>,
}

impl OpenStep {
    pub(super) fn new(step: &Value, index: u64, initial: Option<String>) -> Option<Self> {
        let kind = step_kind(string(step, "type").unwrap_or_default());
        if kind == 0 {
            return None;
        }
        let content = contents(list(step.get("content")));
        let summary = contents(list(step.get("summary")));
        let text = match kind {
            TEXT => text_of(&content),
            REASONING => text_of(&summary),
            _ => String::new(),
        };
        let annotations = content
            .iter()
            .filter(|part| string(part, "type") == Some("text"))
            .flat_map(|part| annotations_of(part.get("annotations")))
            .collect();
        Some(Self {
            index,
            kind,
            text,
            arguments: String::new(),
            initial_arguments: initial.map(Arguments::Raw).or_else(|| {
                step.get("arguments")
                    .filter(|v| v.is_object())
                    .cloned()
                    .map(Arguments::Object)
            }),
            call_id: step
                .get("id")
                .filter(|value| !value.is_null())
                .cloned()
                .unwrap_or_else(|| json!(format!("call-{index}"))),
            name: step
                .get("name")
                .filter(|value| !value.is_null())
                .cloned()
                .unwrap_or_else(|| json!("")),
            signature: step.get("signature").cloned(),
            summary,
            annotations,
        })
    }

    pub(super) fn initial_chunks(&self) -> Vec<Value> {
        let kind = match self.kind {
            TEXT => "text",
            REASONING => "reasoning",
            _ => "tool-call",
        };
        let mut chunks = vec![json!({ "type": "block-start", "index": self.index, "blockType": kind })];
        if !self.text.is_empty() {
            chunks.push(self.text_chunk(&self.text));
        }
        chunks
    }

    fn text_chunk(&self, text: &str) -> Value {
        if self.kind == REASONING {
            json!({ "type": "reasoning-delta", "index": self.index, "text": text, "kind": "summary" })
        } else {
            json!({ "type": "text-delta", "index": self.index, "text": text })
        }
    }

    pub(super) fn delta(&mut self, delta: &Value) -> Option<Value> {
        match delta_action(self.kind, string(delta, "type").unwrap_or_default()) {
            1 => {
                let text = string(delta, "text")?;
                self.text.push_str(text);
                Some(self.text_chunk(text))
            }
            2 => {
                self.annotations.extend(annotations_of(delta.get("annotations")));
                None
            }
            3 => {
                if let Some(signature) = delta.get("signature").filter(|value| value.is_string()) {
                    self.signature = Some(signature.clone());
                }
                None
            }
            4 => self.append_summary(delta.get("content")?),
            5 => self.append_arguments(string(delta, "arguments")?),
            _ => None,
        }
    }

    fn append_summary(&mut self, content: &Value) -> Option<Value> {
        let content = contents(content.as_array().map_or(std::slice::from_ref(content), Vec::as_slice));
        let text = text_of(&content);
        self.summary.extend(content);
        self.text.push_str(&text);
        (!text.is_empty()).then(|| self.text_chunk(&text))
    }

    fn append_arguments(&mut self, text: &str) -> Option<Value> {
        self.arguments.push_str(text);
        let mut chunk = tag("tool-call-delta");
        chunk.insert("index".into(), json!(self.index));
        chunk.insert("id".into(), self.call_id.clone());
        if self.name.as_str() != Some("") {
            chunk.insert("name".into(), self.name.clone());
        }
        chunk.insert("argumentsDelta".into(), json!(text));
        Some(Value::Object(chunk))
    }

    pub(super) fn block(self) -> Value {
        match self.kind {
            TEXT => {
                let mut block = tag("text");
                block.insert("text".into(), json!(self.text));
                if !self.annotations.is_empty() {
                    block.insert("annotations".into(), json!(self.annotations));
                }
                Value::Object(block)
            }
            REASONING => {
                let mut state = serde_json::Map::new();
                put(&mut state, "signature", self.signature.as_ref());
                if !self.summary.is_empty() {
                    state.insert("summary".into(), json!(self.summary));
                }
                json!({ "type": "reasoning", "text": self.text, "kind": "summary", "providerState": state })
            }
            TOOL_CALL => {
                let arguments = if self.arguments.is_empty() {
                    self.initial_arguments.map_or_else(|| "{}".into(), Arguments::into_text)
                } else {
                    self.arguments
                };
                json!({ "type": "tool-call", "id": self.call_id, "name": self.name, "arguments": arguments })
            }
            _ => Value::Null,
        }
    }
}

fn contents(values: &[Value]) -> Vec<Value> {
    values
        .iter()
        .filter(|value| matches!(string(value, "type"), Some("text" | "image")))
        .cloned()
        .collect()
}

fn text_of(content: &[Value]) -> String {
    content
        .iter()
        .filter(|value| string(value, "type") == Some("text"))
        .filter_map(|part| part.get("text"))
        .filter(|value| !value.is_null())
        .map(crate::wire::codec::js_string)
        .collect()
}

pub(super) fn citation(value: &Value) -> bool {
    string(value, "type") == Some("url_citation") && string(value, "url").is_some()
}

fn annotations_of(value: Option<&Value>) -> impl Iterator<Item = Value> {
    list(value).iter().filter_map(|annotation| {
        if !citation(annotation) {
            return None;
        }
        let mut mapped = tag("url-citation");
        mapped.insert("url".into(), json!(string(annotation, "url")?));
        put(
            &mut mapped,
            "title",
            annotation.get("title").filter(|value| value.is_string()),
        );
        put(
            &mut mapped,
            "startIndex",
            annotation.get("start_index").filter(|value| value.is_number()),
        );
        put(
            &mut mapped,
            "endIndex",
            annotation.get("end_index").filter(|value| value.is_number()),
        );
        put(&mut mapped, "providerState", Some(annotation));
        Some(Value::Object(mapped))
    })
}
