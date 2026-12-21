use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};
use std::collections::HashMap;

pub fn build(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let mut rows = HashMap::new();
    let mut starts = Vec::new();
    loop {
        let event = host("next", Value::Null)?;
        if event.is_null() {
            return host("finish", Value::Null);
        }
        if event.get("start").and_then(Value::as_bool) == Some(true) {
            let start = host("readStart", Value::Null)?;
            let id = start.get("id").and_then(Value::as_u64).unwrap_or_default();
            let row = starts.len() + 1;
            rows.insert(id, row);
            let parent = start
                .get("parent")
                .and_then(Value::as_u64)
                .and_then(|key| rows.get(&key).copied());
            let fields = start_fields(&start);
            host(
                "open",
                json!({ "fields": fields, "parent": parent, "status": "unknown" }),
            )?;
            starts.push(start.get("at").cloned().unwrap_or_default());
        } else if let Some(row) = event
            .get("id")
            .and_then(Value::as_u64)
            .and_then(|id| rows.get(&id).copied())
        {
            end(host, row, &starts)?;
        }
    }
}

fn start_fields(start: &Value) -> Vec<(&'static str, Value)> {
    let mut fields = vec![
        ("traceId", start.get("traceId").cloned().unwrap_or_default()),
        ("spanId", start.get("spanId").cloned().unwrap_or_default()),
        ("parentSpanId", start.get("parentSpanId").cloned().unwrap_or_default()),
        ("name", start.get("name").cloned().unwrap_or_default()),
        ("kind", start.get("kind").cloned().unwrap_or_default()),
        ("startedAt", start.get("at").cloned().unwrap_or_default()),
    ];
    fields.extend(
        ["attributes", "input"]
            .into_iter()
            .filter_map(|key| start.get(key).map(|value| (key, value.clone()))),
    );
    fields
}

fn end(host: &mut Effect<'_>, row: usize, starts: &[Value]) -> Result<(), Fault> {
    let status = host("readEndField", json!("status"))?;
    host("assign", json!([row, "status", status]))?;
    let start = host("date", starts.get(row.saturating_sub(1)).cloned().unwrap_or_default())?;
    let end_handle = host("readEndField", json!("at"))?;
    let end = host("date", end_handle)?;
    let duration = start
        .as_f64()
        .zip(end.as_f64())
        .map(|(start, end)| (end - start).max(0.0));
    host("duration", json!([row, duration]))?;
    for key in ["output", "usage", "error"] {
        if let Some(field) = host("readEndOptional", json!(key))?.as_u64() {
            host("assign", json!([row, key, field]))?;
        }
    }
    Ok(())
}
