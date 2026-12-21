use crate::node::{field, put};
use serde_json::{Value, json};

fn key(input: &Value, name: &str) -> String {
    field(input, name).as_str().unwrap_or_default().to_owned()
}

fn error_code(input: &str) -> String {
    let normalized: String = input
        .encode_utf16()
        .take(128)
        .map(|unit| {
            let permitted = u8::try_from(unit)
                .ok()
                .filter(|byte| byte.is_ascii_alphanumeric() || b"_.:-".contains(byte));
            permitted.map_or('_', char::from)
        })
        .collect();
    if normalized.is_empty() {
        "MCP_SERVER_OPERATION_FAILED".into()
    } else {
        normalized
    }
}

pub(super) fn record(input: &Value) -> Value {
    let kind = field(input, "kind");
    let status = field(input, "status");
    let message = match (kind.as_str(), status.as_str()) {
        (Some("logical-start"), _) => "SDK integration operation started",
        (Some("attempt-start"), _) => "SDK integration attempt started",
        (_, Some("success")) => "SDK integration operation completed",
        (_, Some("error")) => "SDK integration operation failed",
        _ => "SDK integration operation aborted",
    };
    if field(input, "ended") == true {
        return Value::Null;
    }
    let mut fields = json!({
        "integrationSchemaVersion": 1, "integrationFamily": "mcp-stdio-server",
        "integrationOperation": field(input, "operation"), "operationId": field(input, "operationId"),
        "kind": kind,
    });
    for name in ["attemptId", "attemptNumber", "status"] {
        if let Some(value) = input.get(name) {
            put(&mut fields, name, value.clone());
        }
    }
    if !status.is_null() {
        let elapsed = field(input, "duration").as_f64().unwrap_or_default().max(0.0);
        put(&mut fields, "durationMs", json!(elapsed));
    }
    if let Some(code) = input.get("code").and_then(Value::as_str) {
        put(&mut fields, "errorCode", json!(error_code(code)));
    }
    json!({ "fields": fields, "message": message, "level": if status == "error" { "error" } else { "info" } })
}

pub(super) fn step(input: &Value) -> Value {
    let mut pending = field(input, "pending").as_array().cloned().unwrap_or_default();
    let token = field(input, "key");
    let mut actions = Vec::new();
    let operation = key(input, "operation");
    let exists = pending.contains(token);
    if token.is_string() && operation == "receive" {
        if exists {
            actions.push(json!({ "key": token, "status": "error", "code": "MCP_REQUEST_ID_REUSED" }));
        } else {
            pending.push(token.clone());
        }
        actions.push(json!({ "key": token, "status": "start" }));
    }
    if token.is_string() && operation == "finish" && exists {
        pending.retain(|item| item != token);
        let mut transition = json!({ "key": token, "status": field(input, "status") });
        if field(input, "status") == "error" {
            put(
                &mut transition,
                "code",
                input
                    .get("code")
                    .cloned()
                    .unwrap_or_else(|| json!("MCP_PROTOCOL_ERROR")),
            );
        }
        actions.push(transition);
    }
    if operation == "abort" {
        actions.extend(pending.iter().map(|key| json!({ "key": key, "status": "aborted" })));
    }
    let notify_idle = operation == "finish" && exists && pending.is_empty();
    json!({ "pending": pending, "actions": actions, "notifyIdle": notify_idle })
}
