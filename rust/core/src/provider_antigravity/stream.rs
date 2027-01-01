use super::{host_error, include, object, raw_text, required, text, uuid};
use crate::io::{AbortSignal, Host, HostError};
use crate::provider_http::policy::Fault;
use serde_json::{Value, json};

#[derive(Default)]
pub struct Translator {
    open: Option<Open>,
    next_index: usize,
    finish: Option<String>,
    saw_tool: bool,
    usage_metadata: Value,
    usage: Option<Value>,
    blocks: Vec<Value>,
}

struct Open {
    index: usize,
    kind: &'static str,
    text: String,
    signature: Option<String>,
}

fn malformed(message: &str) -> Fault {
    Fault::model("MALFORMED_RESPONSE", message)
}

fn candidate_parts(candidate: &Value) -> Result<&[Value], Fault> {
    let Some(content) = candidate.get("content") else {
        return Ok(&[]);
    };
    object(content)?
        .get("parts")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| malformed("Antigravity returned invalid parts"))
}

impl Translator {
    fn next_index(&mut self) -> usize {
        let index = self.next_index;
        self.next_index += 1;
        index
    }

    pub fn event(&mut self, data: &str, host: &impl Host, chunks: &mut Vec<Value>) -> Result<(), Fault> {
        if data == "[DONE]" {
            return Ok(());
        }
        let envelope: Value = crate::service_reply::Reply::Event
            .host(data)
            .ok()
            .filter(Value::is_object)
            .ok_or_else(|| malformed("Antigravity sent an invalid stream event"))?;
        let data = envelope.get("response").map_or(Ok(&envelope), object)?;
        if envelope.get("error").is_some() || data.get("error").is_some() {
            return Err(Fault::model("SERVER", "Antigravity reported a streaming error"));
        }
        if let Some(update) = data.get("usageMetadata") {
            self.update_usage(object(update)?, chunks);
        }
        if let Some(feedback) = data.get("promptFeedback")
            && object(feedback)?.get("blockReason").is_some()
        {
            return Err(Fault::model("INVALID_REQUEST", "Antigravity blocked this prompt"));
        }
        if let Some(candidates) = data.get("candidates") {
            self.candidates(host, candidates, chunks)?;
        }
        Ok(())
    }

    fn update_usage(&mut self, update: &Value, chunks: &mut Vec<Value>) {
        if self.usage_metadata.is_null() {
            self.usage_metadata = json!({});
        }
        for key in [
            "promptTokenCount",
            "cachedContentTokenCount",
            "candidatesTokenCount",
            "thoughtsTokenCount",
            "totalTokenCount",
        ] {
            include(&mut self.usage_metadata, key, update.get(key));
        }
        let raw = &self.usage_metadata;
        let mut usage = json!({});
        include(
            &mut usage,
            "inputTokens",
            combine(raw.get("promptTokenCount"), raw.get("cachedContentTokenCount"), -1.0).as_ref(),
        );
        include(
            &mut usage,
            "outputTokens",
            combine(raw.get("candidatesTokenCount"), raw.get("thoughtsTokenCount"), 1.0).as_ref(),
        );
        for (key, field) in [
            ("cacheReadTokens", "cachedContentTokenCount"),
            ("reasoningTokens", "thoughtsTokenCount"),
            ("totalTokens", "totalTokenCount"),
        ] {
            include(&mut usage, key, raw.get(field));
        }
        chunks.push(json!({ "type": "usage-progress", "usage": usage }));
        self.usage = Some(usage);
    }

    fn candidates(&mut self, host: &impl Host, value: &Value, chunks: &mut Vec<Value>) -> Result<(), Fault> {
        let candidates = value
            .as_array()
            .filter(|items| items.len() <= 1)
            .ok_or_else(|| malformed("Antigravity returned an invalid candidate list"))?;
        let Some(candidate) = candidates.first() else {
            return Ok(());
        };
        let candidate = object(candidate)?;
        for part in candidate_parts(candidate)? {
            if self.finish.is_some() {
                return Err(malformed("Antigravity sent content after completion"));
            }
            self.part(host, object(part)?, chunks)?;
        }
        if candidate.get("finishReason").is_some() {
            self.finish = Some(required(candidate.get("finishReason"), "finish reason")?.into());
        }
        Ok(())
    }

    fn part(&mut self, host: &impl Host, part: &Value, chunks: &mut Vec<Value>) -> Result<(), Fault> {
        if part.get("inlineData").is_some() || part.get("inline_data").is_some() {
            if part.get("thought") != Some(&Value::Bool(true)) {
                let value = part
                    .get("inlineData")
                    .filter(|value| !value.is_null())
                    .or_else(|| part.get("inline_data"))
                    .unwrap_or(&Value::Null);
                self.image(part, value, chunks)?;
            }
        } else if part.get("functionCall").is_some() {
            self.call(host, part, chunks)?;
        } else if let Some(content) = raw_text(part, "text") {
            self.text(part, content, chunks);
        } else if let Some(signature) = raw_text(part, "thoughtSignature") {
            if let Some(open) = self.open.as_mut() {
                open.signature = Some(signature.into());
            } else if let Some(metadata) = self.blocks.last_mut() {
                include(metadata, "thoughtSignature", Some(&json!(signature)));
            } else {
                self.text(&json!({ "thought": true, "thoughtSignature": signature }), "", chunks);
            }
        } else {
            return Err(malformed("Antigravity returned an unsupported part"));
        }
        Ok(())
    }

    fn image(&mut self, part: &Value, inline: &Value, chunks: &mut Vec<Value>) -> Result<(), Fault> {
        let block = inline_image(inline)?;
        self.close(chunks);
        let index = self.next_index();
        let source = block.get("source").unwrap_or(&Value::Null);
        chunks.push(json!({ "type": "block-start", "index": index, "blockType": "image" }));
        chunks.push(
            json!({ "type": "image-delta", "index": index, "itemId": format!("antigravity-image-{index}"),
            "data": source.get("data"), "mediaType": source.get("mediaType") }),
        );
        chunks.push(json!({ "type": "block-end", "index": index, "block": block }));
        let mut metadata = signature(part);
        include(&mut metadata, "blockType", Some(&json!("image")));
        self.blocks.push(metadata);
        Ok(())
    }

    fn text(&mut self, part: &Value, content: &str, chunks: &mut Vec<Value>) {
        let kind = if part.get("thought") == Some(&Value::Bool(true)) {
            "reasoning"
        } else {
            "text"
        };
        if self
            .open
            .as_ref()
            .is_none_or(|open| open.kind != kind || open.signature.is_some())
            || (content.is_empty() && part.get("thoughtSignature").is_some())
        {
            self.close(chunks);
            let index = self.next_index();
            self.open = Some(Open {
                index,
                kind,
                text: String::new(),
                signature: None,
            });
            chunks.push(json!({ "type": "block-start", "index": index, "blockType": kind }));
        }
        if let Some(open) = self.open.as_mut() {
            open.text.push_str(content);
            if let Some(signature) = raw_text(part, "thoughtSignature") {
                open.signature = Some(signature.into());
            }
            let index = open.index;
            chunks.push(if kind == "reasoning" {
                json!({ "type": "reasoning-delta", "index": index, "text": content, "kind": "content" })
            } else {
                json!({ "type": "text-delta", "index": index, "text": content })
            });
        }
    }

    fn call(&mut self, host: &impl Host, part: &Value, chunks: &mut Vec<Value>) -> Result<(), Fault> {
        self.close(chunks);
        let call = object(part.get("functionCall").unwrap_or(&Value::Null))?;
        let id = match raw_text(call, "id").filter(|value| !value.is_empty()) {
            Some(id) => id.into(),
            None => uuid(host).map_err(|error| Fault::new("Error", error.to_string()))?,
        };
        let name = required(call.get("name"), "function name")?;
        let empty = json!({});
        let value = object(call.get("args").filter(|value| !value.is_null()).unwrap_or(&empty))?;
        let mut args = String::new();
        crate::js_json::write_value(value, &mut args, crate::js_json::js_number);
        let index = self.next_index();
        self.saw_tool = true;
        chunks.push(json!({ "type": "block-start", "index": index, "blockType": "tool-call" }));
        chunks
            .push(json!({ "type": "tool-call-delta", "index": index, "id": id, "name": name, "argumentsDelta": args }));
        chunks.push(json!({ "type": "block-end", "index": index,
            "block": { "type": "tool-call", "id": id, "name": name, "arguments": args } }));
        self.blocks.push(signature(part));
        Ok(())
    }

    fn close(&mut self, chunks: &mut Vec<Value>) {
        let Some(open) = self.open.take() else { return };
        let metadata = open
            .signature
            .map_or_else(|| json!({}), |value| json!({ "thoughtSignature": value }));
        let mut block = json!({ "type": open.kind, "text": open.text });
        if open.kind == "reasoning" {
            include(&mut block, "kind", Some(&json!("content")));
            include(&mut block, "providerState", Some(&metadata));
        }
        chunks.push(json!({ "type": "block-end", "index": open.index, "block": block }));
        self.blocks.push(metadata);
    }

    pub fn finish(&mut self, chunks: &mut Vec<Value>) -> Result<(), Fault> {
        let kind = match self.finish.as_deref() {
            Some("STOP") if self.saw_tool => "tool-calls",
            Some("STOP") => "stop",
            Some("MAX_TOKENS") => "max-tokens",
            Some(_) => {
                return Err(Fault::model(
                    "INVALID_REQUEST",
                    "Antigravity generation was blocked or failed",
                ));
            }
            None => {
                return Err(Fault::model(
                    "STREAM_CLOSED",
                    "Antigravity stream ended before completion",
                ));
            }
        };
        self.close(chunks);
        if let Some(usage) = &self.usage {
            chunks.push(json!({ "type": "usage", "usage": usage }));
        }
        chunks.push(json!({ "type": "finish", "reason": { "kind": kind },
            "replayState": { "response": { "protocol": "antigravity" }, "blocks": self.blocks } }));
        Ok(())
    }
}

fn signature(part: &Value) -> Value {
    raw_text(part, "thoughtSignature").map_or_else(|| json!({}), |value| json!({ "thoughtSignature": value }))
}

fn combine(left: Option<&Value>, right: Option<&Value>, sign: f64) -> Option<Value> {
    let left = left?;
    let Some(number) = left.as_f64() else {
        return Some(left.clone());
    };
    right.map_or_else(
        || Some(left.clone()),
        |right| {
            Some(
                right
                    .as_f64()
                    .map_or_else(|| right.clone(), |right| json!(number + sign * right)),
            )
        },
    )
}

pub(super) fn inline_image(value: &Value) -> Result<Value, Fault> {
    let inline = object(value)?;
    let media = inline
        .get("mimeType")
        .filter(|value| !value.is_null())
        .or_else(|| inline.get("mime_type"))
        .and_then(Value::as_str);
    let Some(media @ ("image/png" | "image/jpeg" | "image/webp" | "image/gif")) = media else {
        return Err(malformed("Antigravity returned an unsupported image media type"));
    };
    let data = text(inline, "data");
    let raw = data.trim_end_matches('=');
    if data.is_empty()
        || !data.len().is_multiple_of(4)
        || data.len() - raw.len() > 2
        || !raw
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'+' || byte == b'/')
    {
        return Err(malformed("Antigravity returned invalid base64 image data"));
    }
    Ok(json!({ "type": "image", "source": { "kind": "base64", "mediaType": media, "data": data } }))
}

pub async fn translate(
    host: &impl Host,
    signal: &AbortSignal,
    mut emit: impl AsyncFnMut(Value, &AbortSignal) -> Result<(), HostError>,
) -> Result<Value, Value> {
    let mut translator = Translator::default();
    loop {
        let event = signal
            .race(host.call("nextEvent", Value::Null, signal))
            .await
            .map_err(host_error)?;
        let mut chunks = Vec::new();
        let result = if event.is_null() {
            translator.finish(&mut chunks)
        } else {
            translator.event(text(&event, "data"), host, &mut chunks)
        };
        for chunk in chunks {
            emit(chunk, signal).await.map_err(host_error)?;
        }
        result.map_err(Fault::task_value)?;
        if event.is_null() {
            return Ok(Value::Null);
        }
    }
}
