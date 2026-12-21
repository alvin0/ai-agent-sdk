use crate::io::bridge::{PolicyEffect, PolicyResult};
use crate::observation::valid_id;
use serde_json::{Map, Value, json};

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    Ok(match operation {
        "embeddingTerminalStatus" => status(input),
        "embeddingSafeFailure" => safe_failure(input),
        "embeddingObservationParent" => parent(host)?,
        "embeddingObservationStart" => start(input),
        "embeddingObservationEnd" => end(input),
        "embeddingWarning" => warning(input),
        _ => Value::Null,
    })
}

fn status(code: &Value) -> Value {
    json!(terminal_status(code.as_str()))
}
pub(crate) fn terminal_status(code: Option<&str>) -> &'static str {
    let aborted = matches!(
        code,
        Some(
            crate::embedding::errors::ABORTED
                | "ABORTED"
                | "RUNTIME_OPERATION_ABORTED"
                | "RUNTIME_CLOSING"
                | "RUNTIME_CLOSED"
        )
    );
    if aborted { "aborted" } else { "error" }
}

fn safe_failure(failure: &Value) -> Value {
    let mut result = Map::from_iter([
        ("type".into(), json!("EmbeddingError")),
        (
            "message".into(),
            json!("embedding operation failed; inspect the stable code and request ID"),
        ),
    ]);
    copy_fields(&mut result, failure, &["code", "status"]);
    Value::Object(result)
}

fn parent(host: &mut PolicyEffect<'_>) -> PolicyResult {
    let trace = host("traceId", Value::Null)?;
    if !valid_id(&trace, 32) {
        return Ok(Value::Null);
    }
    let span = host("spanId", Value::Null)?;
    if !valid_id(&span, 16) {
        return Ok(Value::Null);
    }
    let run = host("runId", Value::Null)?;
    if run.as_str().is_none_or(str::is_empty) {
        return Ok(Value::Null);
    }
    let parent = host("parentSpanId", Value::Null)?;
    let parent = if valid_id(&parent, 16) { parent } else { Value::Null };
    Ok(json!({"traceId": trace, "spanId": span, "runId": run, "parentSpanId": parent}))
}

pub(super) fn start(input: &Value) -> Value {
    let facts = input.get("facts").unwrap_or(&Value::Null);
    start_fields(input.get("kind").and_then(Value::as_str), facts)
}

pub(super) fn start_fields(kind: Option<&str>, facts: &Value) -> Value {
    let mut data = Map::with_capacity(6);
    let fields: &[&str] = match kind {
        Some("call") => &["route", "model", "purpose", "itemCount"],
        Some("batch") => &["batchIndex", "itemCount", "byteCount", "estimatedTokens", "dimensions"],
        Some("attempt") => {
            data.insert("dispatchState".into(), json!("not-sent"));
            &["provider", "model", "attemptNumber", "method", "origin"]
        }
        _ => &[],
    };
    copy_fields(&mut data, facts, fields);
    Value::Object(data)
}

pub(super) fn end(input: &Value) -> Value {
    let facts = input.get("facts").unwrap_or(&Value::Null);
    let terminal = input.get("terminal").unwrap_or(&Value::Null);
    let time = |key| input.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN);
    end_fields(
        input.get("kind").and_then(Value::as_str),
        facts,
        terminal,
        time("end") - time("start"),
    )
}

pub(super) fn end_fields(kind: Option<&str>, facts: &Value, terminal: &Value, elapsed: f64) -> Value {
    let mut data = Map::from_iter([("durationMs".into(), json!(elapsed.max(0.0)))]);
    copy_fields(&mut data, terminal, &["status"]);
    match kind {
        Some("call") => {
            copy_fields(&mut data, facts, &["route", "model", "purpose", "itemCount"]);
            copy_fields(
                &mut data,
                terminal,
                &["spaceId", "cacheHits", "providerAttempts", "error"],
            );
        }
        Some("batch") => {
            copy_fields(&mut data, facts, &["batchIndex", "itemCount"]);
            copy_fields(&mut data, terminal, &["error"]);
        }
        Some("attempt") => {
            copy_fields(&mut data, facts, &["origin"]);
            copy_fields(
                &mut data,
                terminal,
                &["dispatchState", "reported", "httpStatus", "providerRequestId", "error"],
            );
            let coverage = if terminal
                .get("dispatchState")
                .is_some_and(|dispatch| dispatch == "not-sent")
            {
                "not-applicable"
            } else if terminal.get("complete") == Some(&Value::Bool(true)) {
                "complete"
            } else if terminal
                .get("reported")
                .and_then(Value::as_object)
                .is_some_and(|usage| !usage.is_empty())
            {
                "partial"
            } else {
                "missing"
            };
            data.insert("coverage".into(), json!(coverage));
        }
        _ => {}
    }
    Value::Object(data)
}

fn copy_fields(target: &mut Map<String, Value>, source: &Value, fields: &[&str]) {
    for &field in fields {
        if let Some(value) = source.get(field) {
            target.insert(field.to_owned(), value.clone());
        }
    }
}

pub(super) fn warning(input: &Value) -> Value {
    let (code, message) = match input.get("kind").and_then(Value::as_str) {
        Some("truncation") if input.get("truncation").is_some_and(|value| value == "allow") => (
            "input-truncated",
            "provider reported that it truncated the input before embedding it",
        ),
        Some("unreported") => (
            "usage-unreported",
            "provider reported no usage for this batch; no token count was assumed",
        ),
        Some("malformed") => (
            "usage-malformed",
            "provider reported usage that could not be read as embedding token counts",
        ),
        _ => return Value::Null,
    };
    json!({"code": code, "message": message})
}
