use super::image_constants::{
    DEFAULT_IMAGE_RETENTION_PLACEHOLDER as DEFAULT_PLACEHOLDER, MAX_IMAGE_RETENTION_PLACEHOLDER_CHARS,
};
use crate::{
    image_retention::summarize_image_retention,
    io::bridge::policy::{Effect, Fault},
    js_json_utf16::{text_size, truncate},
};
use serde_json::{Value, json};

pub fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    if operation == "historyImageBatchCount" {
        return Ok(json!(host("count", Value::Null)?.as_u64().unwrap_or_default()));
    }
    let mut projection = Projection {
        host,
        remaining: 0,
        deltas: Vec::new(),
        receipt: 0..0,
    };
    if operation == "imagePlaceholder" {
        return projection.placeholder();
    }
    let images = projection.count(&json!(0))?;
    if operation == "historyCountImages" {
        return Ok(json!(images));
    }
    // A request projection keeps the latest `input` images; an event projection prunes up to `input`.
    let messages = operation == "historyRetainMessageImages";
    let limit = input.as_u64().unwrap_or_default();
    projection.remaining = if messages {
        images.saturating_sub(limit)
    } else {
        limit.min(images)
    };
    let root = json!(0);
    let output = if projection.remaining == 0 {
        root
    } else if messages {
        projection.map_array(&root, Projection::map_message)?
    } else {
        projection.map_event(&root)?
    };
    let totals = summarize_image_retention(&projection.deltas, projection.receipt)
        .map_err(|error| Fault::new("Error", error.to_string()))?;
    Ok(json!({
        "slot": output, "metrics": {"imagesPruned": totals.images_pruned, "bytesSaved": totals.bytes_saved },
        "serializedBytesDelta": totals.serialized_bytes_delta,
    }))
}

struct Projection<'a, 'host> {
    host: &'a mut Effect<'host>,
    remaining: u64,
    deltas: Vec<f64>,
    receipt: std::ops::Range<usize>,
}

impl Projection<'_, '_> {
    fn count(&mut self, slot: &Value) -> Result<u64, Fault> {
        let node = (self.host)("inspect", slot.clone())?;
        match node.as_str() {
            Some("image") => return Ok(1),
            Some("scalar") => return Ok(0),
            Some("array") => {
                let children = (self.host)("values", slot.clone())?;
                let mut total: u64 = 0;
                for child in children.as_array().into_iter().flatten() {
                    total = total.saturating_add(self.count(child)?);
                }
                return Ok(total);
            }
            _ => {}
        }
        let content = self.field(slot, "content")?;
        if (self.host)("isArray", content.clone())?.as_bool() == Some(true) {
            return if matches!(node.as_str(), Some("container" | "tool-result" | "native-tool-call")) {
                self.count(&content)
            } else {
                Ok(0)
            };
        }
        let message = self.field(slot, "message")?;
        if message.is_null() {
            return Ok(0);
        }
        let count = self.count(&message)?;
        let result = self.field(slot, "result")?;
        let additional = self.field(&result, "additionalContext")?;
        if (self.host)("isArray", additional.clone())?.as_bool() == Some(true) {
            return Ok(count.saturating_add(self.count(&additional)?));
        }
        Ok(count)
    }

    fn map_event(&mut self, slot: &Value) -> Result<Value, Fault> {
        let kind = (self.host)("eventKind", slot.clone())?;
        if !matches!(kind.as_str(), Some("user" | "assistant" | "tool-result")) {
            return Ok(slot.clone());
        }
        let message = self.field(slot, "message")?;
        let next = self.map_message(&message)?;
        if kind.as_str() != Some("tool-result") {
            return self.object(slot, [("message", message, next)]);
        }
        let result = self.field(slot, "result")?;
        let content = self.field(&result, "content")?;
        let remaining = self.remaining;
        self.receipt.start = self.deltas.len();
        self.remaining = u64::try_from(self.receipt.start).unwrap_or(u64::MAX);
        let next_content = self.map_array(&content, Self::map_block)?;
        self.receipt.end = self.deltas.len();
        self.remaining = remaining;
        let additional = self.field(&result, "additionalContext")?;
        let next_additional = if additional.is_null() {
            Value::Null
        } else {
            self.map_array(&additional, Self::map_block)?
        };
        let next_result = self.object(
            &result,
            [
                ("content", content, next_content),
                ("additionalContext", additional, next_additional),
            ],
        )?;
        self.object(slot, [("message", message, next), ("result", result, next_result)])
    }

    fn map_message(&mut self, slot: &Value) -> Result<Value, Fault> {
        let content = self.field(slot, "content")?;
        let next = self.map_array(&content, Self::map_block)?;
        self.object(slot, [("content", content, next)])
    }

    fn map_block(&mut self, slot: &Value) -> Result<Value, Fault> {
        let kind = (self.host)("inspect", slot.clone())?;
        match kind.as_str() {
            Some("image") if self.remaining > 0 => {
                let receipt = (self.host)("replaceImage", slot.clone())?;
                self.remaining -= 1;
                self.deltas
                    .push(receipt.get(1).and_then(Value::as_f64).unwrap_or_default());
                Ok(receipt.get(0).cloned().unwrap_or(Value::Null))
            }
            Some("tool-result" | "native-tool-call") => {
                let content = self.field(slot, "content")?;
                let next = self.map_array(&content, Self::map_block)?;
                if next == content {
                    Ok(slot.clone())
                } else {
                    (self.host)("updateBlock", json!([slot, next]))
                }
            }
            _ => Ok(slot.clone()),
        }
    }

    fn map_array(&mut self, slot: &Value, map: fn(&mut Self, &Value) -> Result<Value, Fault>) -> Result<Value, Fault> {
        let children = (self.host)("arraySlots", slot.clone())?;
        let mut changed = Vec::new();
        for row in children.as_array().into_iter().flatten() {
            let child = row.get(1).unwrap_or(&Value::Null);
            let replacement = map(self, child)?;
            if replacement != *child {
                changed.push(json!([row.get(0), replacement]));
            }
        }
        if changed.is_empty() {
            return Ok(slot.clone());
        }
        (self.host)("updateArray", json!([slot, changed]))
    }

    fn field(&mut self, slot: &Value, key: &str) -> Result<Value, Fault> {
        (self.host)("field", json!([slot, key]))
    }

    fn object<const N: usize>(&mut self, slot: &Value, fields: [(&str, Value, Value); N]) -> Result<Value, Fault> {
        let changes = fields
            .into_iter()
            .filter(|(_, before, after)| before != after)
            .map(|(key, _, after)| json!([key, after]))
            .collect::<Vec<_>>();
        if changes.is_empty() {
            return Ok(slot.clone());
        }
        (self.host)("updateObject", json!([slot, changes]))
    }

    fn placeholder(&mut self) -> Result<Value, Fault> {
        let text = (self.host)("placeholderText", Value::Null)?;
        let text = text.as_str().unwrap_or(DEFAULT_PLACEHOLDER);
        let length = text_size(text).0;
        Ok(json!(if length > MAX_IMAGE_RETENTION_PLACEHOLDER_CHARS {
            truncate(text, MAX_IMAGE_RETENTION_PLACEHOLDER_CHARS)
        } else {
            text.to_owned()
        }))
    }
}
