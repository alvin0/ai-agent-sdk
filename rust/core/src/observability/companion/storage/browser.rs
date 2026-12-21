use crate::io::bridge::sync_policy::Fault;
use crate::observation::string;
use serde_json::{Value, json};
use std::collections::HashSet;

pub(super) fn dispatch(operation: &str, input: &Value) -> Result<Value, Fault> {
    Ok(match operation {
        "browser.id" => {
            if !super::safe_id(string(Some(input))) {
                return Err(Fault::invalid(
                    "IndexedDB observation exporter id must be a safe 1-64 character identifier",
                ));
            }
            input.clone()
        }
        "browser.schemaVersion" => json!(1),
        "browser.schema" => schema(),
        "browser.duplicate" => json!(matches_duplicate(input)),
        "browser.sameBatch" => json!(same_batch(input.get("existing"), input.get("submitted"))),
        "browser.evictEvent" => Value::Array(
            array(input.get("eventIds"))
                .iter()
                .filter(|id| Some(*id) != input.get("eventId"))
                .cloned()
                .collect(),
        ),
        "browser.assignBatch" => batch(input),
        "browser.recoverable" => json!(input.is_null() || input == "event"),
        _ => return Err(Fault::invalid("unknown IndexedDB observation policy operation")),
    })
}

pub(super) fn matches_duplicate(input: &Value) -> bool {
    let duplicate = input.get("duplicate").unwrap_or(&Value::Null);
    let identity = input.get("identity").unwrap_or(&Value::Null);
    duplicate.get("eventId") == identity.get("id")
        && duplicate.get("payloadJson") == input.get("payloadJson")
        && duplicate.get("runId") == identity.get("runId")
        && duplicate.get("sequence") == identity.get("sequence")
}

pub(super) fn array(value: Option<&Value>) -> &[Value] {
    value.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

pub(super) fn same_batch(existing: Option<&Value>, submitted: Option<&Value>) -> bool {
    let submitted: HashSet<_> = array(submitted).iter().filter_map(Value::as_str).collect();
    array(existing).iter().all(|id| submitted.contains(string(Some(id))))
}

pub(super) fn batch(input: &Value) -> Value {
    let records = array(input.get("records"));
    let order = records
        .iter()
        .filter_map(|record| {
            let raw = record.get("order")?;
            Some((raw.as_f64()?, raw))
        })
        .min_by(|(left, _), (right, _)| left.total_cmp(right))
        .map(|(_, raw)| raw);
    let event_ids: Vec<_> = records.iter().filter_map(|record| record.get("eventId")).collect();
    json!({
        "batchId": input.get("batchId"), "createdAt": input.get("createdAt"), "eventIds": event_ids, "order": order,
    })
}

fn schema() -> Value {
    json!([
        {
            "name": "events",
            "options": {"keyPath": ["runId", "sequence"]},
            "indexes": [
                ["eventId", "eventId", {"unique": true}],
                ["priorityOrder", ["priority", "order"]],
                ["order", "order", {"unique": true}],
                ["batchId", "batchId"]
            ]
        },
        {
            "name": "batches",
            "options": {"keyPath": "batchId"},
            "indexes": [["order", "order", {"unique": true}]]
        },
        {"name": "meta", "options": {"keyPath": "key"}, "indexes": []}
    ])
}
