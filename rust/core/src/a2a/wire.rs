//! Transform the shared protobuf representation at the JSON-RPC boundary.
use super::{
    messages::{self, field, insert, items, text},
    peer::A2aError,
    tasks::TaskState,
};
use serde_json::{Value, json};

pub(super) fn request(frame: &Value) -> Value {
    let input = field(frame, "message");
    let parts = items(input, "parts")
        .iter()
        .map(|part| {
            let content = field(part, "content");
            json!({(text(content,"$case")):field(content,"value"),"mediaType":field(part,"mediaType")})
        })
        .collect::<Vec<_>>();
    let mut message = json!({"role":"ROLE_USER","messageId":field(input,"messageId"),"parts":parts,
        "metadata":field(input,"metadata")});
    if !text(input, "contextId").is_empty() {
        insert(&mut message, "contextId", field(input, "contextId").clone());
    }
    let mut configuration = field(frame, "configuration").clone();
    if let Some(fields) = configuration.as_object_mut() {
        fields.remove("returnImmediately");
    }
    json!({"message":message,"configuration":configuration,"metadata":field(frame,"metadata")})
}

pub(super) fn result(packet: Value) -> Result<Value, A2aError> {
    if let Some(error) = packet.pointer("/rpcError/error") {
        return Err(A2aError(text(error, "message").into()));
    }
    if let Some(detail) = packet.get("message").and_then(Value::as_str) {
        return Err(A2aError(detail.into()));
    }
    let result = field(&packet, "result");
    if let Some(message) = result.get("message") {
        return Ok(messages::message_result(&decode(message.clone())));
    }
    let mut task = result
        .get("task")
        .cloned()
        .filter(Value::is_object)
        .ok_or_else(|| A2aError("Missing A2A task or message".into()))?;
    if let Some(status) = task.get_mut("status") {
        if let Some(state) = status.get_mut("state").filter(|value| value.is_string()) {
            let kind: TaskState = serde_json::from_value(state.clone())?;
            *state = json!(kind.number());
        }
        if let Some(message) = status.get_mut("message") {
            *message = decode(message.take());
        }
    }
    for name in ["history", "artifacts"] {
        if let Some(rows) = task.get_mut(name).and_then(Value::as_array_mut) {
            for row in rows {
                *row = decode(row.take());
            }
        }
    }
    Ok(messages::task_result(&task))
}

fn decode(mut item: Value) -> Value {
    if text(&item, "role") == "ROLE_AGENT" {
        insert(&mut item, "role", json!(messages::AGENT));
    }
    if let Some(parts) = item.get_mut("parts").and_then(Value::as_array_mut) {
        for part in parts {
            if let Some(value) = part.get("text") {
                *part = messages::part("text", value, text(part, "mediaType"));
            }
        }
    }
    item
}
