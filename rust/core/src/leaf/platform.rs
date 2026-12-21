use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "capabilityStart" => start(input, host),
        "capabilityEnd" => finish(input, host),
        "capabilityErrorStatus" => Ok(json!(if input == &Value::Bool(true) {
            "aborted"
        } else {
            "error"
        })),
        _ => Err(Fault::new("TypeError", "Unknown Core platform operation")),
    }
}

fn start(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let family = input.get("family").and_then(Value::as_str).unwrap_or_default();
    let name = input.get("name").and_then(Value::as_str).unwrap_or_default();
    let allowed = super::constants::CAPABILITY_OPERATIONS
        .iter()
        .any(|(scope, operations)| *scope == family && operations.contains(&name));
    if !allowed {
        return Err(Fault::new("TypeError", "Invalid core capability operation"));
    }
    let operation = host("randomId", Value::Null)?;
    let started = host("clock", Value::Null)?;
    let base = json!({ "integrationSchemaVersion": 1, "integrationFamily": family,
        "integrationOperation": name, "operationId": operation });
    emit(
        host,
        &base,
        ("info", "SDK capability operation started"),
        json!({ "kind": "logical-start" }),
    )?;
    let attempt = host("randomId", Value::Null)?;
    let attempt_started = host("clock", Value::Null)?;
    emit(
        host,
        &base,
        ("info", "SDK capability attempt started"),
        json!({
            "kind": "attempt-start", "attemptId": attempt, "attemptNumber": 1,
        }),
    )?;
    Ok(json!({ "base": base, "attempt": attempt, "started": started, "attemptStarted": attempt_started }))
}

fn finish(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    if input.get("terminal") == Some(&Value::Bool(true)) {
        return Ok(Value::Null);
    }
    host("markTerminal", Value::Null)?;
    let status = input.get("status").and_then(Value::as_str).unwrap_or_default();
    let state = input.get("state").unwrap_or(&Value::Null);
    let base = state.get("base").unwrap_or(&Value::Null);
    let (level, message, code) = match status {
        "success" => ("info", "SDK capability operation completed", None),
        "aborted" => ("info", "SDK capability operation aborted", None),
        _ => ("error", "SDK capability operation failed", Some(error_code(host)?)),
    };
    let mut physical = json!({ "kind": "attempt-terminal", "attemptId": state.get("attempt"), "attemptNumber": 1,
        "status": status, "durationMs": elapsed(state.get("attemptStarted"), host)? });
    let mut logical = json!({ "kind": "logical-terminal", "status": status });
    if let Some(code) = code {
        for fields in [&mut physical, &mut logical] {
            if let Some(fields) = fields.as_object_mut() {
                fields.insert("errorCode".into(), json!(code));
            }
        }
    }
    emit(host, base, (level, message), physical)?;
    let duration = elapsed(state.get("started"), host)?;
    if let Some(fields) = logical.as_object_mut() {
        fields.insert("durationMs".into(), json!(duration));
    }
    emit(host, base, (level, message), logical)?;
    Ok(Value::Null)
}

pub(super) fn elapsed(start: Option<&Value>, host: &mut Effect<'_>) -> Result<f64, Fault> {
    let end = host("clock", Value::Null)?;
    let duration = end.as_f64().unwrap_or(f64::NAN) - start.and_then(Value::as_f64).unwrap_or(f64::NAN);
    Ok(if duration.is_finite() { duration.max(0.0) } else { 0.0 })
}

fn error_code(host: &mut Effect<'_>) -> Result<String, Fault> {
    for field in ["code", "name"] {
        let value = host("ownError", json!(field))?;
        if let Some(value) = value.as_str().filter(|code| !code.is_empty()) {
            return Ok(crate::js_json_utf16::units(value)
                .into_iter()
                .take(128)
                .map(|unit| {
                    char::from_u32(u32::from(unit))
                        .filter(|c| c.is_ascii_alphanumeric() || "_.:-".contains(*c))
                        .unwrap_or('_')
                })
                .collect());
        }
    }
    Ok("CAPABILITY_OPERATION_FAILED".into())
}

pub(super) fn emit(
    host: &mut Effect<'_>,
    base: &Value,
    (level, message): (&str, &str),
    fields: Value,
) -> Result<(), Fault> {
    let mut record = base.as_object().cloned().unwrap_or_default();
    if let Value::Object(fields) = fields {
        record.extend(fields);
    }
    host("log", json!({ "level": level, "message": message, "fields": record }))?;
    Ok(())
}
