use crate::io::bridge::policy::{Effect, Fault};
use crate::provider_http::taxonomy;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};

const FALLBACK: &str = "model adapter failed";
const FIELDS: [&str; 5] = ["message", "code", "status", "providerRetryAfterMs", "requestId"];

/// Recognize a context-window failure in provider text, including namespaced provider codes.
pub fn is_context_window_exceeded_error(detail: &str) -> bool {
    if detail.is_ascii() {
        return taxonomy::context(detail);
    }
    taxonomy::context(&code_units(detail.encode_utf16()))
}

// Match bounded wildcards over code units, including two positions per astral character.
fn code_units(units: impl IntoIterator<Item = u16>) -> String {
    units
        .into_iter()
        .map(|unit| char::from_u32(u32::from(unit)).unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "contextOverflow" | "quotaExceeded" => {
            let text = input.as_str().unwrap_or_default();
            if operation == "contextOverflow" && !text.contains(crate::js_json_utf16::MARKER) {
                return Ok(json!(is_context_window_exceeded_error(text)));
            }
            let detail = code_units(crate::js_json_utf16::units(text));
            let predicate = if operation == "contextOverflow" {
                taxonomy::context
            } else {
                taxonomy::quota
            };
            Ok(json!(predicate(&detail)))
        }
        "modelError" => validate_model_error(input, host),
        "modelFailure" => normalize_failure(input, host),
        "diagnosticCode" => diagnostic(input, host),
        "errorChain" => Ok(json!(render(input.clone(), host))),
        "identityConflict" => identity_conflict(input, host),
        _ => Err(Fault::new("TypeError", "Unknown Core error operation")),
    }
}

// The binding can validate host strings by length without converting
// their UTF-16 contents to a JSON string and back.
pub(crate) fn field_error(field: &str, number: Option<f64>, nonempty: bool) -> Option<String> {
    let (valid, requirement) = match field {
        "status" => (
            number.is_some_and(|n| n.fract() == 0.0 && (100.0..=599.0).contains(&n)),
            "an integer from 100 through 599",
        ),
        "providerRetryAfterMs" => (
            number.is_some_and(|n| n.is_finite() && n > 0.0),
            "a positive finite number",
        ),
        _ => (nonempty, "a non-empty string"),
    };
    (!valid).then(|| format!("ModelError {field} must be {requirement}"))
}

fn valid(field: &str, value: &Value) -> bool {
    field_error(field, value.as_f64(), value.as_str().is_some_and(|s| !s.is_empty())).is_none()
}

fn limit(field: &str) -> usize {
    match field {
        "message" => 2048,
        "code" => 128,
        _ => 1024,
    }
}

fn bounded(field: &str, value: &Value) -> bool {
    valid(field, value)
        && value
            .as_str()
            .is_none_or(|text| crate::js_json_utf16::text_size(text).1 <= limit(field))
}

fn validate_model_error(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let mut result = Map::new();
    for field in FIELDS {
        let field_value = if matches!(field, "message" | "code") {
            input.get(field).cloned().unwrap_or_default()
        } else {
            let reply = host("option", json!(field))?;
            let Some(value) = reply.get("value") else { continue };
            value.clone()
        };
        if let Some(message) = field_error(
            field,
            field_value.as_f64(),
            field_value.as_str().is_some_and(|s| !s.is_empty()),
        ) {
            return Err(Fault::new("Error", message));
        }
        result.insert(field.into(), field_value);
    }
    Ok(Value::Object(result))
}

fn read(host: &mut Effect<'_>, object: &Value, field: &str) -> Result<Value, Fault> {
    host("own", json!([object, field]))
}

fn carried_failure(root: &Value, host: &mut Effect<'_>) -> Result<Option<Value>, Fault> {
    let snapshot = read(host, root, "failure")?;
    let Some(snapshot) = snapshot.get("ref") else {
        return Ok(None);
    };
    if host("record", snapshot.clone())? != Value::Bool(true) {
        return Ok(None);
    }
    let fields = FIELDS
        .into_iter()
        .map(|field| read(host, snapshot, field).map(|value| (field, value)))
        .collect::<Result<Vec<_>, _>>()?;
    let mut result = Map::new();
    for (field, reply) in fields {
        if reply.get("invalid") == Some(&Value::Bool(true)) {
            return Ok(None);
        }
        match reply.get("value") {
            Some(value) if bounded(field, value) => {
                result.insert(field.into(), value.clone());
            }
            None if !matches!(field, "message" | "code") && reply.get("ref").is_none() => {}
            _ => return Ok(None),
        }
    }
    let code = read(host, root, "code")?;
    if result.get("code") != code.get("value") {
        return Ok(None);
    }
    Ok(Some(Value::Object(result)))
}

fn normalize_failure(root: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    if let Some(snapshot) = carried_failure(root, host).ok().flatten() {
        return Ok(snapshot);
    }
    let message;
    let mut code = json!("UNKNOWN");
    if host("isError", root.clone()).ok() == Some(Value::Bool(true)) {
        message = read(host, root, "message")?.get("value").cloned().unwrap_or_default();
        let candidate = read(host, root, "code")?;
        if host("isSdkError", root.clone()).ok() == Some(Value::Bool(true))
            && let Some(value) = candidate.get("value").filter(|value| bounded("code", value))
        {
            code = value.clone();
        }
    } else {
        message = host("string", root.clone()).unwrap_or_default();
    }
    Ok(json!({
        "message": if bounded("message", &message) { message } else { json!(FALLBACK) },
        "code": code,
    }))
}

fn diagnostic(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let mut path = HashSet::new();
    let mut current = input.clone();
    for _ in 0..16 {
        if !path.insert(current.as_u64()) {
            break;
        }
        let field = read(host, &current, "code")?;
        if let Some(code) = field.get("value").and_then(Value::as_str)
            && code != "AGENT_RUN_FAILED"
            && code.len() <= 128
            && code.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
            && code
                .bytes()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
        {
            return Ok(json!(code));
        }
        let Some(next) = read(host, &current, "cause")?.get("ref").cloned() else {
            break;
        };
        current = next;
    }
    Ok(Value::Null)
}

/// Return the earliest repeated identity. Each host supplies its native key equality operation.
pub(crate) fn first_repeat<I: Copy, T, F, E>(
    entries: impl IntoIterator<Item = (I, T)>,
    mut remember: impl FnMut(T, I) -> Result<Option<F>, E>,
) -> Result<Option<(F, I)>, E> {
    for (index, item) in entries {
        if let Some(first) = remember(item, index)? {
            return Ok(Some((first, index)));
        }
    }
    Ok(None)
}

fn identity_conflict(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let mut seen = HashMap::new();
    let count = input.as_u64().unwrap_or_default();
    let conflict = first_repeat((0..count).map(|i| (i, ())), |(), index| {
        let key = host("identity", json!(index))?.as_u64().unwrap_or_default();
        Ok::<_, Fault>(seen.insert(key, index))
    })?;
    Ok(json!(conflict))
}

struct ErrorFrame {
    id: Option<u64>,
    message: String,
    members: Vec<String>,
    pending: std::vec::IntoIter<Value>,
    cause: Option<Value>,
    awaiting_cause: bool,
}

fn error_frame(current: &Value, host: &mut Effect<'_>) -> Result<Result<String, ErrorFrame>, Fault> {
    if host("errorType", current.clone())? != Value::Bool(true) {
        return Ok(Ok(host("unknownMessage", current.clone())?
            .as_str()
            .unwrap_or_default()
            .to_owned()));
    }
    let message = host("errorMessage", current.clone())?
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let members = host("errorMembers", current.clone())?
        .as_array()
        .cloned()
        .unwrap_or_default();
    Ok(Err(ErrorFrame {
        id: current.as_u64(),
        message,
        members: Vec::with_capacity(members.len()),
        pending: members.into_iter(),
        cause: Some(current.clone()),
        awaiting_cause: false,
    }))
}

fn render(root: Value, host: &mut Effect<'_>) -> String {
    let mut next = Some(root);
    let mut completed = None;
    let mut stack = Vec::<ErrorFrame>::new();
    let mut path = HashSet::new();
    loop {
        if let Some(current) = next.take() {
            completed = enter_error(&mut stack, &mut path, &current, host);
        }
        let Some(frame) = stack.last_mut() else {
            return completed.unwrap_or_default();
        };
        if frame.awaiting_cause {
            let cause = completed.take().unwrap_or_default();
            let output = finish_error(frame, &cause);
            path.remove(&frame.id);
            stack.pop();
            completed = Some(output);
            continue;
        }
        if let Some(member) = completed.take() {
            frame.members.push(member);
        }
        next = frame.pending.next();
        if next.is_some() {
            continue;
        }
        frame.awaiting_cause = true;
        if let Some(current) = frame.cause.take() {
            match host("errorCause", current) {
                Ok(value) => next = value.as_u64().map(|_| value),
                Err(_) => {
                    path.remove(&frame.id);
                    stack.pop();
                    completed = Some("<unrenderable value>".to_owned());
                }
            }
        }
    }
}

fn finish_error(frame: &ErrorFrame, cause: &str) -> String {
    let mut output = frame.message.clone();
    if !frame.members.is_empty() {
        output.push_str(&format!(" [{}]", frame.members.join("; ")));
    }
    if !cause.is_empty() && cause != frame.message {
        output.push_str(": ");
        output.push_str(cause);
    }
    output
}

fn enter_error(
    stack: &mut Vec<ErrorFrame>,
    path: &mut HashSet<Option<u64>>,
    current: &Value,
    host: &mut Effect<'_>,
) -> Option<String> {
    let id = current.as_u64();
    if !path.insert(id) {
        return Some("<circular cause>".to_owned());
    }
    let text = match error_frame(current, host) {
        Ok(Err(frame)) => {
            stack.push(frame);
            return None;
        }
        Ok(Ok(text)) => text,
        Err(_) => "<unrenderable value>".to_owned(),
    };
    path.remove(&id);
    Some(text)
}
