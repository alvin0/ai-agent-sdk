use super::indexed;
use crate::wire::codec::{js_string, parse_value, put, string, tag};
use serde_json::{Map, Value, json};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Text,
    Reasoning,
    Tool,
    Native,
}

impl Kind {
    pub(super) fn from_wire(content: &Value) -> Option<Self> {
        Some(match string(content, "type")? {
            "text" => Self::Text,
            "thinking" | "redacted_thinking" => Self::Reasoning,
            "tool_use" => Self::Tool,
            "server_tool_use" => Self::Native,
            _ => return None,
        })
    }
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Reasoning => "reasoning",
            Self::Tool => "tool-call",
            Self::Native => "native-tool-call",
        }
    }
}

pub(super) struct OpenBlock {
    pub(super) kind: Kind,
    pub(super) index: Option<Value>,
    pub(super) text: String,
    pub(super) id: Option<Value>,
    pub(super) closed: bool,
    pub(super) native_result: Option<Value>,
    name: Option<Value>,
    signature: Option<Value>,
    redacted: Option<Value>,
    native_call: Option<Value>,
    arguments: String,
    annotations: Vec<Value>,
}

impl OpenBlock {
    pub(super) fn new(content: &Value, index: Option<&Value>) -> Option<Self> {
        let kind = Kind::from_wire(content)?;
        let discriminator = string(content, "type");
        let text = match discriminator {
            Some("text") => string(content, "text"),
            Some("thinking") => string(content, "thinking"),
            _ => None,
        }
        .unwrap_or_default()
        .into();
        let tool = matches!(kind, Kind::Tool | Kind::Native);
        let id = if tool {
            content.get("id").cloned()
        } else {
            Some(json!(format!(
                "block-{}",
                index.map_or_else(|| "undefined".into(), js_string)
            )))
        };
        let name = if tool {
            content.get("name").cloned()
        } else {
            Some(json!(""))
        };
        Some(Self {
            kind,
            index: index.cloned(),
            id,
            name,
            text,
            closed: false,
            native_result: None,
            signature: (discriminator == Some("thinking"))
                .then(|| content.get("signature"))
                .flatten()
                .cloned(),
            redacted: (discriminator == Some("redacted_thinking"))
                .then(|| content.get("data"))
                .flatten()
                .cloned(),
            native_call: (kind == Kind::Native).then(|| content.clone()),
            arguments: String::new(),
            annotations: Vec::new(),
        })
    }

    pub(super) fn delta(&mut self, delta: &Value, index: Option<&Value>) -> Option<Value> {
        match string(delta, "type")? {
            "text_delta" => self.text_delta(delta.get("text")?, index, "text-delta"),
            "thinking_delta" => self.text_delta(delta.get("thinking")?, index, "reasoning-delta"),
            "signature_delta" => {
                self.signature = delta.get("signature").cloned();
                None
            }
            "input_json_delta" => self.arguments_delta(delta, index),
            "citations_delta" => {
                self.annotations.extend(delta.get("citation").and_then(annotation));
                None
            }
            _ => None,
        }
    }

    fn text_delta(&mut self, text: &Value, index: Option<&Value>, kind: &str) -> Option<Value> {
        if let Some(text) = text.as_str() {
            self.text.push_str(text);
        }
        let mut chunk = indexed(kind, index);
        put(&mut chunk, "text", Some(text));
        Some(Value::Object(chunk))
    }

    fn arguments_delta(&mut self, delta: &Value, index: Option<&Value>) -> Option<Value> {
        let part = delta.get("partial_json")?;
        if let Some(text) = part.as_str() {
            self.arguments.push_str(text);
        }
        if self.kind != Kind::Tool {
            return None;
        }
        let mut chunk = indexed("tool-call-delta", index);
        put(&mut chunk, "id", self.id.as_ref());
        put(
            &mut chunk,
            "name",
            self.name
                .as_ref()
                .filter(|name| name.as_str().is_some_and(|name| !name.is_empty())),
        );
        put(&mut chunk, "argumentsDelta", Some(part));
        Some(Value::Object(chunk))
    }

    pub(super) fn block(&self) -> Value {
        let mut block = tag(self.kind.label());
        match self.kind {
            Kind::Text => {
                block.insert("text".into(), json!(self.text));
                if !self.annotations.is_empty() {
                    block.insert("annotations".into(), json!(self.annotations));
                }
            }
            Kind::Reasoning => {
                block.insert("text".into(), json!(self.text));
                block.insert("providerState".into(), self.reasoning_state());
            }
            Kind::Tool => {
                put(&mut block, "id", self.id.as_ref());
                put(&mut block, "name", self.name.as_ref());
                block.insert(
                    "arguments".into(),
                    json!(if self.arguments.is_empty() {
                        "{}"
                    } else {
                        &self.arguments
                    }),
                );
            }
            Kind::Native => self.native_block(&mut block),
        }
        Value::Object(block)
    }

    fn reasoning_state(&self) -> Value {
        if let Some(data) = &self.redacted {
            return json!({ "kind": "redacted_thinking", "data": data });
        }
        let mut state = Map::new();
        state.insert("kind".into(), json!("thinking"));
        put(&mut state, "signature", self.signature.as_ref());
        Value::Object(state)
    }

    fn native_block(&self, output: &mut Map<String, Value>) {
        let mut call = self
            .native_call
            .as_ref()
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let arguments = if self.arguments.is_empty() {
            call.get("input").cloned()
        } else {
            parse_value(&self.arguments).ok()
        }
        .unwrap_or_else(|| json!({}));
        call.insert("input".into(), arguments.clone());
        let mut state = Map::new();
        state.insert("call".into(), Value::Object(call));
        put(&mut state, "result", self.native_result.as_ref());
        put(output, "id", self.id.as_ref());
        if let Some(name) = self.name.as_ref().and_then(Value::as_str) {
            output.insert("name".into(), json!(name.replace('_', "-")));
        }
        output.insert("arguments".into(), arguments);
        output.insert("content".into(), json!([]));
        output.insert("providerState".into(), Value::Object(state));
    }
}

pub(super) fn annotation(citation: &Value) -> Option<Value> {
    if string(citation, "type") != Some("web_search_result_location") {
        return None;
    }
    let mut annotation = tag("url-citation");
    annotation.insert("url".into(), json!(string(citation, "url")?));
    put(
        &mut annotation,
        "title",
        citation.get("title").filter(|value| value.is_string()),
    );
    annotation.insert("providerState".into(), citation.clone());
    Some(Value::Object(annotation))
}
