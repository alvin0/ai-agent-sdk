use super::platform::{elapsed, emit};
use crate::{
    io::bridge::policy::{Effect, Fault},
    js_json_utf16::units,
};
use serde_json::{Value, json};

pub(crate) fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "integrationStart" => start(input, host),
        "integrationAttempt" => attempt(input, host),
        "integrationFinish" => finish(input, host),
        "integrationCode" => code(input, host),
        "integrationScope" => {
            identity(input, "integration scope")?;
            Ok(Value::Null)
        }
        _ => Err(Fault::new("TypeError", "Unknown integration operation")),
    }
}

fn field<'a>(input: &'a Value, key: &str) -> &'a Value {
    input.get(key).unwrap_or(&Value::Null)
}

fn identity(value: &Value, label: &str) -> Result<(), Fault> {
    if value
        .as_str()
        .is_some_and(|value| (1..=64).contains(&units(value).len()))
    {
        return Ok(());
    }
    Err(Fault::new("TypeError", format!("{label} must contain 1-64 characters")))
}

fn start(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let name = field(input, "operation");
    let family = field(input, "family");
    if field(input, "profile") == "mcp-server" {
        identity(family, "integration family")?;
    }
    identity(name, "integration operation")?;
    if field(input, "profile") == "mcp-server" && !server_operation(family, name) {
        return Err(Fault::new("TypeError", "Invalid MCP integration operation"));
    }
    let operation_id = host("randomId", Value::Null)?;
    let started = host("clock", Value::Null)?;
    let base = json!({
        "integrationSchemaVersion": 1, "integrationFamily": family,
        "integrationOperation": name, "operationId": operation_id,
    });
    emit(
        host,
        &base,
        ("info", "SDK integration operation started"),
        json!({ "kind": "logical-start" }),
    )?;
    Ok(json!({ "base": base, "started": started }))
}

fn server_operation(family: &Value, name: &Value) -> bool {
    match family.as_str() {
        Some("mcp-web-server" | "mcp-stdio-server")
            if matches!(name.as_str(), Some("request" | "tool-call" | "agent-call")) =>
        {
            true
        }
        Some("mcp-stdio-server") => name == "close",
        _ => false,
    }
}

fn attempt(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let number = field(input, "number");
    if !number
        .as_f64()
        .is_some_and(|value| value.fract() == 0.0 && (1.0..=9_007_199_254_740_991.0).contains(&value))
    {
        return Err(Fault::new(
            "TypeError",
            "integration attemptNumber must be a positive safe integer",
        ));
    }
    let id = host("randomId", Value::Null)?;
    let started = host("clock", Value::Null)?;
    let extras = json!({ "attemptId": id, "attemptNumber": number });
    let mut details = extras.clone();
    put(&mut details, "kind", json!("attempt-start"));
    let mut base = field(input, "base").clone();
    emit(host, &base, ("info", "SDK integration attempt started"), details)?;
    if let (Some(base), Value::Object(extras)) = (base.as_object_mut(), extras) {
        base.extend(extras);
    }
    Ok(json!({ "base": base, "started": started }))
}

fn finish(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    if field(input, "terminal") == true {
        return Ok(Value::Null);
    }
    host("markTerminal", Value::Null)?;
    let state = field(input, "state");
    let base = field(state, "base");
    let status = field(input, "status");
    let (level, message) = match status.as_str() {
        Some("success") => ("info", "SDK integration operation completed"),
        Some("error") => ("error", "SDK integration operation failed"),
        _ => ("info", "SDK integration operation aborted"),
    };
    let kind = if base.get("attemptId").is_some() {
        "attempt-terminal"
    } else {
        "logical-terminal"
    };
    let duration = elapsed(state.get("started"), host)?;
    let mut details = json!({ "kind": kind, "status": status, "durationMs": duration });
    if let Some(code) = input.get("code") {
        let code = code
            .as_str()
            .ok_or_else(|| Fault::new("TypeError", "value.replace is not a function"))?;
        put(&mut details, "errorCode", normalize(code, input));
    }
    emit(host, base, (level, message), details)?;
    Ok(Value::Null)
}

fn code(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    for key in ["code", "name"] {
        if let Some(code) = host("errorField", json!(key))?.as_str() {
            return Ok(normalize(code, input));
        }
    }
    Ok(normalize("", input))
}

fn normalize(code: &str, input: &Value) -> Value {
    if code.is_empty() {
        return json!(if field(input, "profile") == "a2a" {
            "A2A_OPERATION_FAILED"
        } else {
            "INTEGRATION_ERROR"
        });
    }
    json!(
        units(code)
            .into_iter()
            .take(128)
            .map(|unit| {
                u8::try_from(unit)
                    .ok()
                    .filter(|byte| byte.is_ascii_alphanumeric() || b"_.:-".contains(byte))
                    .map_or('_', char::from)
            })
            .collect::<String>()
    )
}

fn put(value: &mut Value, key: &str, item: Value) {
    if let Some(object) = value.as_object_mut() {
        object.insert(key.into(), item);
    }
}
