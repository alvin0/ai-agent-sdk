use super::browser;
use crate::io::{AbortSignal, Host, HostError};
use serde_json::{Value, json};

pub async fn transact(
    operation: &str,
    host: &impl Host,
    input: &Value,
    signal: &AbortSignal,
) -> Result<Value, HostError> {
    match operation {
        "browser.stage" => stage(host, input, signal).await,
        "browser.ack" => acknowledge(host, input, signal).await,
        "browser.assign" => assign(host, input, signal).await,
        _ => Err(HostError::Other("unknown IndexedDB transaction".into())),
    }
}

async fn stage(host: &impl Host, input: &Value, signal: &AbortSignal) -> Result<Value, HostError> {
    let stored = host.call("readStage", Value::Null, signal).await?;
    let identity = field(input, "identity");
    let payload = field(input, "payloadJson");
    if let Some(duplicate) = stored
        .get("sameId")
        .filter(|value| !value.is_null())
        .or_else(|| stored.get("sameKey").filter(|value| !value.is_null()))
    {
        let matches = browser::matches_duplicate(
            &json!({ "duplicate": duplicate, "identity": identity, "payloadJson": payload }),
        );
        if matches {
            return Ok(Value::Null);
        }
        return reject(host, "identity", signal).await;
    }
    let mut usage = usage(stored.get("usage"));
    let bytes = payload.as_str().map_or(0, str::len);
    if !fits(&usage, bytes, input) {
        usage = host.call("evict", usage, signal).await?;
    }
    if !fits(&usage, bytes, input) {
        return reject(host, "quota", signal).await;
    }
    let event = json!({
        "itemKind": identity.get("itemKind"), "runId": identity.get("runId"), "sequence": identity.get("sequence"),
        "eventId": identity.get("id"), "priority": identity.get("priority"), "order": usage.get("nextOrder"),
        "bytes": bytes, "payloadJson": payload,
    });
    update_usage(&mut usage, 1, bytes as f64);
    let order = super::number(&usage, "nextOrder") + 1.0;
    insert(&mut usage, "nextOrder", json!(order));
    host.call("putStage", json!({ "event": event, "usage": usage }), signal)
        .await
}

async fn acknowledge(host: &impl Host, batch_id: &Value, signal: &AbortSignal) -> Result<Value, HostError> {
    let batch = host.call("readBatch", batch_id.clone(), signal).await?;
    if batch.is_null() {
        return Ok(json!(0));
    }
    let stored_usage = host.call("readUsage", Value::Null, signal).await?;
    let mut usage = usage(Some(&stored_usage));
    let mut removed = 0_u64;
    for id in browser::array(batch.get("eventIds")) {
        let event = host.call("readEvent", id.clone(), signal).await?;
        if event.get("batchId") != Some(batch_id) {
            continue;
        }
        let key = json!([event.get("runId"), event.get("sequence")]);
        host.call("deleteEvent", key, signal).await?;
        update_usage(&mut usage, -1, -super::number(&event, "bytes"));
        removed += 1;
    }
    host.call("commitAck", json!({ "batchId": batch_id, "usage": usage }), signal)
        .await?;
    Ok(json!(removed))
}

async fn assign(host: &impl Host, input: &Value, signal: &AbortSignal) -> Result<Value, HostError> {
    let batch_id = field(input, "batchId");
    let existing = host.call("readBatch", batch_id.clone(), signal).await?;
    if !existing.is_null() {
        let submitted = host.call("submitted", Value::Null, signal).await?;
        if browser::same_batch(existing.get("eventIds"), Some(&submitted)) {
            return Ok(Value::Null);
        }
        return reject(host, "batch", signal).await;
    }
    let candidates = collect_batch_events(host, signal).await?;
    let Some(records) = candidates else {
        return reject(host, "missing", signal).await;
    };
    if records.is_empty() {
        return Ok(Value::Null);
    }
    let batch =
        browser::batch(&json!({ "batchId": batch_id, "createdAt": input.get("createdAt"), "records": records }));
    host.call("putBatch", batch, signal).await
}

async fn collect_batch_events(host: &impl Host, signal: &AbortSignal) -> Result<Option<Vec<Value>>, HostError> {
    let mut records = Vec::new();
    loop {
        let identity = host.call("nextIdentity", Value::Null, signal).await?;
        if identity.is_null() {
            return Ok(Some(records));
        }
        let event = host.call("readEvent", field(&identity, "id").clone(), signal).await?;
        if !event.is_null() {
            records.push(event);
        } else if identity.get("priority").and_then(Value::as_str) == Some("critical") {
            return Ok(None);
        }
    }
}

pub(super) fn update_usage(usage: &mut Value, count: i32, bytes: f64) {
    let event_count = super::number(usage, "eventCount") + f64::from(count);
    let total_bytes = super::number(usage, "totalBytes") + bytes;
    insert(usage, "eventCount", json!(event_count));
    insert(usage, "totalBytes", json!(total_bytes));
}

fn usage(value: Option<&Value>) -> Value {
    value
        .filter(|value| !value.is_null())
        .cloned()
        .unwrap_or_else(|| json!({ "key": "usage", "eventCount": 0, "totalBytes": 0, "nextOrder": 1 }))
}

fn fits(usage: &Value, bytes: usize, options: &Value) -> bool {
    super::number(usage, "eventCount") < super::number(options, "maxEvents")
        && super::number(usage, "totalBytes") + bytes as f64 <= super::number(options, "maxBytes")
}

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

fn insert(value: &mut Value, key: &str, field: Value) {
    if let Some(map) = value.as_object_mut() {
        map.insert(key.to_owned(), field);
    }
}

async fn reject(host: &impl Host, reason: &str, signal: &AbortSignal) -> Result<Value, HostError> {
    host.call("reject", json!(reason), signal).await?;
    Err(HostError::Other(format!("IndexedDB transaction rejected: {reason}")))
}
