//! Projection of JSON carried by the binding when a payload cannot fit in a
//! bounded Value. RPC parameters, result data and extension blocks remain
//! validated JSON tokens. The ordinary message and RPC rules choose the output.
use super::{messages, rpc};
use crate::{js_json, js_json_utf16};
use serde_json::{Map, Value, value::RawValue};
use std::collections::{BTreeMap, VecDeque};

type Fields<'a> = BTreeMap<String, &'a RawValue>;
type Target<'a> = (&'a Value, &'a RawValue);

pub(super) fn project(operation: &str, input: &str) -> Option<String> {
    let text = match operation {
        "rpcRequest" => rpc_request(input)?,
        "request" => request(input)?,
        "normalizeResult" | "partsToContent" => {
            let (source,): (&RawValue,) = serde_json::from_str(input).ok()?;
            if operation == "partsToContent" {
                incoming(source)?
            } else {
                messages::normalize(&summary(source)?).to_string()
            }
        }
        _ => return None,
    };
    Some(js_json_utf16::decode_with(text, true))
}

fn write(packet: &Value, mut targets: VecDeque<Target<'_>>) -> Option<String> {
    let mut out = String::new();
    js_json::write_with(packet, &mut out, js_json::js_number, &mut |node| {
        if targets.front().is_some_and(|(slot, _)| std::ptr::eq(*slot, node)) {
            return targets.pop_front().map(|(_, raw)| raw);
        }
        None
    });
    targets.is_empty().then_some(out)
}

fn rpc_request(input: &str) -> Option<String> {
    let (method, params, id): (String, &RawValue, Value) = serde_json::from_str(input).ok()?;
    let packet = rpc::request(&method, &Value::Null, &id);
    write(&packet, [(packet.get("params")?, params)].into())
}

/// Keep the actual id and error checks even when the result itself is opaque.
pub(super) fn rpc_reply(args: &[Value]) -> Option<String> {
    let [text, id, method, stream] = args else { return None };
    let raw = text.as_str()?;
    let encoded = js_json_utf16::encode(raw);
    let mut fields: Fields<'_> = serde_json::from_str(&encoded).ok()?;
    let result = fields.remove("result")?;
    let mut header = pick(&fields, &["id", "error"])?;
    header.insert("result".into(), Value::Null);
    let reply = rpc::response(
        &Value::Object(header),
        id,
        method.as_str()?,
        stream.as_bool()?.then_some(raw),
    );
    let mut targets = VecDeque::new();
    if let Some(slot) = reply.get("result") {
        targets.push_back((slot, result));
    }
    Some(js_json_utf16::decode_with(write(&reply, targets)?, true))
}

fn pick(fields: &Fields<'_>, keys: &[&str]) -> Option<Map<String, Value>> {
    let mut map = Map::new();
    for key in keys {
        if let Some(value) = fields.get(*key) {
            map.insert((*key).to_owned(), serde_json::from_str(value.get()).ok()?);
        }
    }
    Some(map)
}

fn request(input: &str) -> Option<String> {
    let (fields, context, options): (Fields<'_>, Value, Value) = serde_json::from_str(input).ok()?;
    let mut message = pick(&fields, &["teamId", "messageId", "sender", "senderAgentId"])?;
    let blocks: Vec<&RawValue> = serde_json::from_str(fields.get("content")?.get()).ok()?;
    let mut slots = Vec::new();
    let mut content = Vec::new();
    for (index, block) in blocks.into_iter().enumerate() {
        if let Ok(value) = serde_json::from_str(block.get()) {
            content.push(value);
        } else {
            let kind: Fields<'_> = serde_json::from_str(block.get()).ok()?;
            content.push(Value::Object(pick(&kind, &["type"])?));
            slots.push((index, block));
        }
    }
    message.insert("content".into(), Value::Array(content));
    let packet = messages::send_request(&Value::Object(message), &context, &options);
    let parts = packet.pointer("/message/parts")?;
    let mut targets = VecDeque::new();
    for (index, raw) in slots {
        let field = parts.get(index)?.get("content")?;
        if field.get("$case")? == "data" {
            targets.push_back((field.get("value")?, raw));
        }
    }
    write(&packet, targets)
}

enum Payload {
    TextOnly,
    Incoming,
}

fn content(raw: &RawValue, use_as: &Payload) -> Option<Value> {
    let fields: Fields<'_> = serde_json::from_str(raw.get()).ok()?;
    let mut body = pick(&fields, &["$case"])?;
    if let Some(value) = fields.get("value") {
        let slot = match use_as {
            Payload::Incoming if body.get("$case")?.as_str()? == "data" => Value::String(value.get().to_owned()),
            Payload::TextOnly if !value.get().starts_with('"') => return Some(Value::Object(body)),
            _ => serde_json::from_str(value.get()).ok()?,
        };
        body.insert("value".into(), slot);
    }
    Some(Value::Object(body))
}

fn parts(source: &RawValue, use_as: Payload) -> Option<Vec<Value>> {
    let parts: Vec<Fields<'_>> = serde_json::from_str(source.get()).ok()?;
    let mut blocks = Vec::new();
    for part in parts {
        let mut fields = pick(&part, &["mediaType"])?;
        if let Some(raw) = part.get("content") {
            fields.insert("content".into(), content(raw, &use_as)?);
        }
        blocks.push(Value::Object(fields));
    }
    Some(blocks)
}

fn incoming(source: &RawValue) -> Option<String> {
    let blocks = parts(source, Payload::Incoming)?;
    Some(
        messages::project_parts(&Value::Array(blocks), |value| {
            value.as_str().unwrap_or_default().to_owned()
        })
        .to_string(),
    )
}

// A reply's public summary never reads metadata or data part payloads.
fn summary(source: &RawValue) -> Option<Value> {
    let fields: Fields<'_> = serde_json::from_str(source.get()).ok()?;
    let mut out = message(&fields)?;
    for key in ["artifacts", "history"] {
        if let Some(raw) = fields.get(key) {
            let parts: Vec<Fields<'_>> = serde_json::from_str(raw.get()).ok()?;
            let children = parts.iter().map(message).collect::<Option<Vec<_>>>()?;
            out.insert(
                key.into(),
                Value::Array(children.into_iter().map(Value::Object).collect()),
            );
        }
    }
    if let Some(raw) = fields.get("status") {
        let status: Fields<'_> = serde_json::from_str(raw.get()).ok()?;
        let mut selected = pick(&status, &["state"])?;
        if let Some(item) = status.get("message") {
            let value: Fields<'_> = serde_json::from_str(item.get()).ok()?;
            selected.insert("message".into(), Value::Object(message(&value)?));
        }
        out.insert("status".into(), Value::Object(selected));
    }
    Some(Value::Object(out))
}

fn message(fields: &Fields<'_>) -> Option<Map<String, Value>> {
    let mut out = pick(fields, &["messageId", "id", "role", "contextId", "taskId"])?;
    if let Some(raw) = fields.get("parts") {
        out.insert("parts".into(), Value::Array(parts(raw, Payload::TextOnly)?));
    }
    Some(out)
}
