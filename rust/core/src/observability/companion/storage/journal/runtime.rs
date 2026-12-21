use super::{checksum, envelope, event, field, identity, line, terminal};
use crate::io::bridge::sync_policy::{Fault, Host};
use crate::observation::string;
use serde_json::{Value, json};

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    match operation {
        "journal.runtimeCapture" => capture(input, host),
        "journal.runtimeRead" => read(input, host),
        "journal.runtimeBatch" => Ok(batch(input)),
        _ => Err(Fault::invalid("unknown journal frame policy operation")),
    }
}

fn capture(payload: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let item = host("parse", payload.clone())?;
    let identified = identity(&item);
    let kind = field(&identified, "kind");
    let id = field(&identified, "id");
    if !valid_item(&item, kind, id, host)? {
        return Err(Fault::new("JournalCorrupt", "invalid runtime journal item"));
    }
    let hash = json!(checksum(string(Some(payload))));
    let priority = if kind == "event" {
        field(&item, "priority")
    } else {
        &json!("critical")
    };
    Ok(json!({
        "kind": kind, "id": id, "key": field(&identified, "key"), "payloadJson": payload, "payloadHash": hash,
        "line": frame(&identified, payload, Some(&hash)), "priority": priority,
    }))
}

fn frame(identity: &Value, payload: &Value, hash: Option<&Value>) -> Value {
    let hash = hash.cloned().unwrap_or_else(|| json!(checksum(string(Some(payload)))));
    line(&json!({
        "itemKind": field(identity, "kind"), "itemId": field(identity, "id"), "payloadJson": payload, "sha256": hash
    }))
}

fn read(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let frame = host("parse", field(input, "line").clone())?;
    if !envelope(&json!({"envelope": frame, "runtime": true})) {
        return Err(Fault::new("Error", "invalid frame"));
    }
    let payload = field(&frame, "payloadJson");
    let item = host("parse", payload.clone())?;
    let kind = field(&frame, "itemKind");
    let id = field(&frame, "itemId");
    if !valid_item(&item, kind, id, host)? {
        return Err(Fault::new("Error", "invalid journal item"));
    }
    let key = format!("{}:{}", string(Some(kind)), string(Some(id)));
    Ok(json!({
        "segment": field(input, "segment"), "line": field(input, "lineNumber"),
        "kind": kind, "id": id, "key": key, "item": item, "payloadJson": payload
    }))
}

fn valid_item(item: &Value, kind: &Value, id: &Value, host: &mut Host<'_>) -> Result<bool, Fault> {
    if kind == "event" {
        event(&json!({"event": item, "eventId": id}), host)
    } else {
        terminal(&json!({"record": item, "runId": id}), host)
    }
}

fn batch(input: &Value) -> Value {
    let mut keys = Vec::new();
    let mut hashes = Vec::new();
    let mut event_ids = Vec::new();
    let mut run_ids = Vec::new();
    for item in input.get("items").and_then(Value::as_array).into_iter().flatten() {
        keys.push(field(item, "key"));
        hashes.push(field(item, "payloadHash"));
        let ids = if field(item, "kind") == "event" {
            &mut event_ids
        } else {
            &mut run_ids
        };
        ids.push(field(item, "id"));
    }
    let batch_id = field(input, "batchId");
    json!({
        "batchId": batch_id, "keys": keys, "payloadHash": checksum(&json!(hashes).to_string()),
        "acknowledgment": { "batchId": batch_id, "acceptedEventIds": event_ids, "acceptedRunIds": run_ids },
    })
}
