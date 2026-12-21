mod runtime;

use crate::io::bridge::sync_policy::{Fault, Host};
use crate::observation::{string, valid_id, validation};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    Ok(match operation {
        "journal.event" => json!(event(input, host)?),
        "journal.terminal" => json!(terminal(input, host)?),
        "journal.checksum" => json!(checksum(string(Some(input)))),
        "journal.line" => line(input),
        "journal.envelope" => json!(envelope(input)),
        "journal.identity" => identity(input),
        "journal.acknowledgments" => json!(
            input
                .as_array()
                .is_some_and(|ids| ids.iter().all(|id| valid_id(id, 32)))
        ),
        "journal.cursor" => json!(
            input.get("schemaVersion") == Some(&json!(1))
                && input
                    .get("acknowledgedEventIds")
                    .and_then(Value::as_array)
                    .is_some_and(|ids| ids.iter().all(|id| id.as_str().is_some_and(
                        |id| id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
                    )))
        ),
        _ => return runtime::dispatch(operation, input, host),
    })
}

fn identity(input: &Value) -> Value {
    let kind = if input.get("kind") == Some(&json!("run-terminal-record")) {
        "run-terminal-record"
    } else {
        "event"
    };
    let id = input.get(if kind == "event" { "eventId" } else { "runId" });
    json!({ "kind": kind, "id": id, "key": format!("{kind}:{}", string(id)) })
}

fn event(input: &Value, host: &mut Host<'_>) -> Result<bool, Fault> {
    let event = field(input, "event");
    let event_id = field(input, "eventId");
    if valid_event_fields(event, event_id) {
        date(event.get("occurredAt"), host)
    } else {
        Ok(false)
    }
}

pub(crate) fn valid_event_fields(event: &Value, event_id: &Value) -> bool {
    let resource = field(event, "resource");
    let correlation = field(event, "correlation");
    event.get("schemaVersion") == Some(&json!(1))
        && event.get("eventId") == Some(event_id)
        && valid_id(event_id, 32)
        && validation::clock(field(event, "sequence"), field(event, "monotonicMs")).is_ok()
        && validation::discriminators(field(event, "name"), field(event, "phase"), field(event, "priority")).is_ok()
        && resource.get("sdkName") == Some(&json!("ai-agent-sdk"))
        && !string(resource.get("sdkVersion")).is_empty()
        && matches!(string(resource.get("runtime")), "browser" | "edge" | "node" | "unknown")
        && valid_correlation(correlation)
        && field(event, "data").is_object()
}

fn valid_correlation(correlation: &Value) -> bool {
    valid_id(field(correlation, "traceId"), 32)
        && valid_id(field(correlation, "spanId"), 16)
        && correlation
            .get("parentSpanId")
            .is_some_and(|id| id.is_null() || valid_id(id, 16))
        && !string(correlation.get("runId")).is_empty()
        && validation::OPTIONAL_CORRELATION
            .iter()
            .all(|key| correlation.get(key).is_none_or(|value| !string(Some(value)).is_empty()))
}

fn terminal(input: &Value, host: &mut Host<'_>) -> Result<bool, Fault> {
    let record = field(input, "record");
    let run_id = string(input.get("runId"));
    let valid = record.get("kind") == Some(&json!("run-terminal-record"))
        && record.get("runId") == input.get("runId")
        && (1..=128).contains(&crate::js_json_utf16::text_size(run_id).0)
        && valid_id(field(record, "traceId"), 32)
        && record
            .get("durationMs")
            .and_then(Value::as_f64)
            .is_some_and(|duration| duration >= 0.0)
        && matches!(
            string(record.get("status")),
            "success" | "error" | "aborted" | "rejected" | "unknown"
        )
        && field(record, "usage").is_object()
        && field(record, "modelCalls").is_array()
        && field(record, "toolSourceSnapshots").is_array()
        && field(record, "operationCounts").is_object()
        && field(record, "errors").is_array()
        && record.get("delivery").is_none();
    Ok(valid && date(record.get("startedAt"), host)? && date(record.get("endedAt"), host)?)
}

fn date(value: Option<&Value>, host: &mut Host<'_>) -> Result<bool, Fault> {
    if let Some(value) = value.filter(|value| value.is_string()) {
        Ok(host("isoDate", value.clone())? == Value::Bool(true))
    } else {
        Ok(false)
    }
}

fn line(input: &Value) -> Value {
    let payload = input.get("payloadJson");
    let hash = input.get("sha256");
    let envelope = if let Some(kind) = input.get("itemKind") {
        json!({"schemaVersion": 1, "itemKind": kind, "itemId": input.get("itemId"),
            "payloadJson": payload, "sha256": hash})
    } else {
        json!({"schemaVersion": 1, "eventId": input.get("eventId"), "payloadJson": payload, "sha256": hash})
    };
    json!(format!("{envelope}\n"))
}

#[cfg(feature = "js-glue")]
pub(crate) fn event_envelope(envelope: &Value) -> bool {
    valid_envelope(envelope, false)
}

fn envelope(input: &Value) -> bool {
    let envelope = field(input, "envelope");
    valid_envelope(envelope, input.get("runtime") == Some(&Value::Bool(true)))
}

fn valid_envelope(envelope: &Value, runtime: bool) -> bool {
    let identity = if runtime {
        matches!(string(envelope.get("itemKind")), "event" | "run-terminal-record")
            && field(envelope, "itemId").is_string()
    } else {
        field(envelope, "eventId").is_string()
    };
    identity
        && envelope.get("schemaVersion") == Some(&json!(1))
        && envelope
            .get("payloadJson")
            .and_then(Value::as_str)
            .is_some_and(|payload| {
                envelope
                    .get("sha256")
                    .and_then(Value::as_str)
                    .is_some_and(|hash| checksum(payload) == hash)
            })
}

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

fn checksum(payload: &str) -> String {
    use crate::js_json_utf16::{MARKER, units};
    let decoded;
    let bytes = if payload.contains(MARKER) {
        decoded = String::from_utf16_lossy(&units(payload));
        decoded.as_bytes()
    } else {
        payload.as_bytes()
    };
    format!("{:x}", Sha256::digest(bytes))
}

#[cfg(test)]
mod tests {
    use super::{Digest, Sha256, checksum};
    use crate::js_json_utf16::{MARKER, units};

    #[test]
    fn hashes_the_same_bytes_on_both_utf16_paths() {
        let lefts = ["", "café", "👩", r"raw \ud800", "\0"];
        let rights = ["", "ASCII", "🦀", "\\", "\n"];
        let middles = [
            String::new(),
            MARKER.to_string(),
            format!("{MARKER}{MARKER}"),
            format!("{MARKER}\u{e001}"),
        ];
        let edges = lefts
            .into_iter()
            .flat_map(|left| rights.into_iter().map(move |right| (left, right)));
        for (left, right) in edges {
            for middle in &middles {
                let payload = format!("{left}{middle}{right}");
                let before = String::from_utf16_lossy(&units(&payload));
                assert_eq!(checksum(&payload), format!("{:x}", Sha256::digest(before.as_bytes())));
            }
        }
    }
}
