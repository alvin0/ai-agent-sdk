use super::super::{ResponsesError, ResponsesStream, js_string, list, put, string};
use crate::model::BlockType;
use serde_json::{Map, Value, json};

#[derive(Clone, Copy)]
pub(super) enum ItemKind {
    Text = 0,
    Reasoning = 1,
    Tool = 2,
    Native = 3,
}

impl ItemKind {
    pub(super) fn from_wire(kind: Option<&str>) -> Option<Self> {
        match kind? {
            "message" => Some(Self::Text),
            "reasoning" => Some(Self::Reasoning),
            "function_call" => Some(Self::Tool),
            "image_generation_call" | "web_search_call" => Some(Self::Native),
            _ => None,
        }
    }

    pub(super) fn block_type(self) -> BlockType {
        match self {
            Self::Text => BlockType::Text,
            Self::Reasoning => BlockType::Reasoning,
            Self::Tool => BlockType::ToolCall,
            Self::Native => BlockType::NativeToolCall,
        }
    }
}

pub(super) struct Item {
    pub index: u32,
    pub kind: ItemKind,
    text: String,
    args: String,
    call_id: Value,
    name: Value,
    native_name: &'static str,
    summary_index: Option<Value>,
    content_index: Option<Value>,
    phase: Option<&'static str>,
}

impl Item {
    pub(super) fn new(index: u32, kind: ItemKind, item: &Value, id: &Value) -> Self {
        Self {
            index,
            kind,
            text: String::new(),
            args: String::new(),
            call_id: nonnull(item.get("call_id")).unwrap_or(id).clone(),
            name: nonnull(item.get("name")).cloned().unwrap_or_else(|| json!("")),
            native_name: if string(item, "type") == Some("image_generation_call") {
                "image-generation"
            } else {
                "web-search"
            },
            summary_index: None,
            content_index: None,
            phase: phase(item),
        }
    }

    pub(super) fn text_delta(&mut self, delta: &Value) -> Value {
        append(&mut self.text, delta);
        let mut chunk = json!({ "type": "text-delta", "index": self.index, "text": delta });
        insert_optional(&mut chunk, "phase", self.phase.map(|phase| json!(phase)));
        chunk
    }

    pub(super) fn tool_delta(&mut self, delta: &Value) -> Value {
        append(&mut self.args, delta);
        let mut chunk = json!({ "type": "tool-call-delta", "index": self.index, "id": self.call_id });
        if self.name.as_str().is_some_and(|name| !name.is_empty()) {
            insert_optional(&mut chunk, "name", Some(self.name.clone()));
        }
        insert_optional(&mut chunk, "argumentsDelta", Some(delta.clone()));
        chunk
    }

    pub(super) fn reasoning_delta(
        &mut self,
        event: &Value,
        summary: bool,
        flow: &mut ResponsesStream,
    ) -> Result<Value, ResponsesError> {
        let (part, key, previous, kind) = if summary {
            (1, "summary_index", &mut self.summary_index, "summary")
        } else {
            (2, "content_index", &mut self.content_index, "content")
        };
        let current = event.get(key);
        let changed = !same_part(current, previous.as_ref());
        let flags = part | (u32::from(current.is_some()) << 2) | (u32::from(changed) << 3);
        let separator = if flow.reasoning_delta(self.index, flags)? {
            "\n\n"
        } else {
            ""
        };
        if summary || current.is_some() {
            *previous = current.cloned();
        }
        let text = format!("{separator}{}", event.get("delta").map_or_else(String::new, js_string));
        self.text.push_str(&text);
        Ok(json!({ "type": "reasoning-delta", "index": self.index, "text": text, "kind": kind }))
    }

    pub(super) fn partial_image(&self, event: &Value, id: &Value, image_media_type: &str) -> Option<Value> {
        let data = event.get("partial_image_b64")?;
        let mut chunk = json!({
            "type": "image-delta", "index": self.index, "itemId": id, "data": data, "mediaType": image_media_type,
        });
        insert_optional(&mut chunk, "partialIndex", event.get("partial_image_index").cloned());
        Some(chunk)
    }

    pub(super) fn done(&self, item: &Value, media_type: &str, flow: &ResponsesStream) -> Result<Value, ResponsesError> {
        Ok(match self.kind {
            ItemKind::Text => self.done_text(item),
            ItemKind::Reasoning => self.done_reasoning(item, flow)?,
            ItemKind::Tool => self.done_tool(item),
            ItemKind::Native => self.done_native(item, media_type),
        })
    }

    fn done_text(&self, item: &Value) -> Value {
        let content = list(item.get("content"));
        let text = content
            .iter()
            .filter_map(|part| string(part, "text"))
            .collect::<String>();
        let text = if text.is_empty() { &self.text } else { &text };
        let mut block = json!({ "type": "text", "text": text });
        insert_optional(
            &mut block,
            "phase",
            phase(item).or(self.phase).map(|phase| json!(phase)),
        );
        let annotations = content
            .iter()
            .flat_map(|part| list(part.get("annotations")))
            .filter_map(annotation)
            .collect::<Vec<_>>();
        if !annotations.is_empty() {
            insert_optional(&mut block, "annotations", Some(Value::Array(annotations)));
        }
        block
    }

    fn done_reasoning(&self, item: &Value, flow: &ResponsesStream) -> Result<Value, ResponsesError> {
        let summary = reasoning_parts(item, "summary", false);
        let content = reasoning_parts(item, "content", true);
        let flags = u32::from(!summary.is_empty())
            | (u32::from(!self.text.is_empty()) << 1)
            | (u32::from(!content.is_empty()) << 2);
        let plan = flow.reasoning_done(self.index, flags)?;
        let text = match plan & 3 {
            1 => summary.join("\n\n"),
            2 => self.text.clone(),
            _ => content.join("\n\n"),
        };
        let mut state = Map::new();
        for (key, from) in [("id", "id"), ("encryptedContent", "encrypted_content")] {
            put(&mut state, key, item.get(from).filter(|value| value.is_string()));
        }
        if !summary.is_empty() {
            state.insert("summary".into(), json!(summary));
        }
        if !content.is_empty() {
            state.insert("content".into(), json!(content));
        }
        let mut block = json!({ "type": "reasoning", "text": text });
        let label = match plan >> 2 {
            1 => Some(json!("summary")),
            2 => Some(json!("content")),
            _ => None,
        };
        insert_optional(&mut block, "kind", label);
        insert_optional(&mut block, "providerState", Some(Value::Object(state)));
        Ok(block)
    }

    fn done_tool(&self, item: &Value) -> Value {
        let args = string(item, "arguments")
            .filter(|args| !args.is_empty())
            .unwrap_or(&self.args);
        json!({
            "type": "tool-call",
            "id": nonnull(item.get("call_id")).unwrap_or(&self.call_id),
            "name": nonnull(item.get("name")).unwrap_or(&self.name),
            "arguments": if args.is_empty() { "{}" } else { args },
        })
    }

    fn done_native(&self, item: &Value, media_type: &str) -> Value {
        let image = string(item, "result").filter(|data| self.native_name == "image-generation" && !data.is_empty());
        let content = image
            .map(|data| {
                json!({
                    "type": "image", "source": { "kind": "base64", "mediaType": media_type, "data": data },
                })
            })
            .into_iter()
            .collect::<Vec<_>>();
        let mut provider_state = item.clone();
        if let (Some(_), Some(fields)) = (image, provider_state.as_object_mut()) {
            fields.shift_remove("result");
        }
        let mut block = json!({
            "type": "native-tool-call",
            "id": nonnull(item.get("id")).unwrap_or(&self.call_id),
            "name": self.native_name,
        });
        insert_optional(
            &mut block,
            "status",
            item.get("status").filter(|value| value.is_string()).cloned(),
        );
        insert_optional(&mut block, "arguments", item.get("action").cloned());
        insert_optional(&mut block, "content", Some(Value::Array(content)));
        insert_optional(&mut block, "providerState", Some(provider_state));
        block
    }
}

fn phase(item: &Value) -> Option<&'static str> {
    match string(item, "phase") {
        Some("commentary") => Some("commentary"),
        Some("final_answer") => Some("final-answer"),
        _ => None,
    }
}

fn nonnull(value: Option<&Value>) -> Option<&Value> {
    value.filter(|value| !value.is_null())
}

fn append(text: &mut String, delta: &Value) {
    if let Some(value) = nonnull(Some(delta)) {
        text.push_str(&js_string(value));
    }
}

fn same_part(left: Option<&Value>, right: Option<&Value>) -> bool {
    match (left, right) {
        (Some(Value::Array(_) | Value::Object(_)), _) => false,
        (Some(Value::Number(left)), Some(Value::Number(right))) => left.as_f64() == right.as_f64(),
        _ => left == right,
    }
}

fn insert_optional(value: &mut Value, key: &str, field: Option<Value>) {
    if let (Some(object), Some(field)) = (value.as_object_mut(), field) {
        object.insert(key.into(), field);
    }
}

fn annotation(annotation: &Value) -> Option<Value> {
    if string(annotation, "type") != Some("url_citation") {
        return None;
    }
    let mut result = Map::new();
    result.insert("type".into(), json!("url-citation"));
    result.insert("url".into(), json!(string(annotation, "url")?));
    put(
        &mut result,
        "title",
        annotation.get("title").filter(|value| value.is_string()),
    );
    for (key, from) in [("startIndex", "start_index"), ("endIndex", "end_index")] {
        put(&mut result, key, annotation.get(from).filter(|value| value.is_number()));
    }
    Some(Value::Object(result))
}

fn reasoning_parts<'a>(item: &'a Value, key: &str, raw: bool) -> Vec<&'a str> {
    list(item.get(key))
        .iter()
        .filter(|part| !raw || string(part, "type") == Some("reasoning_text"))
        .filter_map(|part| string(part, "text"))
        .filter(|text| !text.is_empty())
        .collect()
}
