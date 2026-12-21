use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};
use serde_json::{Value, json};
use std::collections::HashSet;

pub(super) fn batch(host: &mut PolicyEffect<'_>) -> PolicyResult {
    let items = limit(host("option", json!("maxItems"))?, 256, 4_096)?;
    let max_bytes = limit(host("option", json!("maxBytes"))?, 524_288, 16_777_216)?;
    let content = host("option", json!("content"))?;
    let content = if content.is_null() { json!("none") } else { content };
    if !matches!(content.as_str(), Some("none" | "metadata")) {
        return Err(invalid_batch());
    }
    let counts = host("lists", json!(items))?;
    let events = counts.get(0).and_then(Value::as_u64).ok_or_else(invalid_batch)?;
    let records = counts.get(1).and_then(Value::as_u64).ok_or_else(invalid_batch)?;
    let total = events.saturating_add(records);
    if total == 0 || total > items {
        return Err(invalid_batch());
    }
    let mut used = host("envelope", Value::Null)?.as_u64().ok_or_else(invalid_batch)?;
    let events = batch_rows(host, "event", events, (&content, &mut used, max_bytes))?;
    let records = batch_rows(host, "record", records, (&content, &mut used, max_bytes))?;
    if !unique(&events) || !unique(&records) {
        return Err(invalid_batch());
    }
    let id = host("random", json!(16))?;
    let fixed = id.as_str().is_some_and(|id| {
        id.len() == 32
            && id
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    });
    if !fixed
        && host("serialized", id.clone())?
            .as_u64()
            .is_none_or(|bytes| bytes > max_bytes)
    {
        return Err(invalid_batch());
    }
    Ok(id)
}

fn batch_rows(
    host: &mut PolicyEffect<'_>,
    kind: &str,
    count: u64,
    budget: (&Value, &mut u64, u64),
) -> Result<Vec<String>, Value> {
    let (content, used, max) = budget;
    let mut ids = Vec::new();
    for index in 0..count {
        let row = host(kind, json!([index, content]))?;
        let bytes = row.get("bytes").and_then(Value::as_u64).ok_or_else(invalid_batch)?;
        *used = used.saturating_add(bytes).saturating_add(u64::from(index > 0));
        if *used > max {
            return Err(invalid_batch());
        }
        ids.push(
            row.get("id")
                .and_then(Value::as_str)
                .ok_or_else(invalid_batch)?
                .to_owned(),
        );
    }
    Ok(ids)
}

fn unique(ids: &[String]) -> bool {
    let mut seen = HashSet::new();
    ids.iter().all(|id| seen.insert(id))
}

fn limit(value: Value, default: u64, maximum: u64) -> Result<u64, Value> {
    if value.is_null() {
        return Ok(default);
    }
    value
        .as_u64()
        .filter(|value| (1..=maximum).contains(value))
        .ok_or_else(invalid_batch)
}

fn invalid_batch() -> Value {
    policy_fault("TypeError", "Observation delivery data is invalid")
}

pub(super) fn extension_ids(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let name = input.as_str().unwrap_or_default();
    let entries = host("entries", json!(64))?.as_u64().unwrap_or_default();
    let mut ids = Vec::new();
    for index in 0..entries {
        let id = host("id", json!(index))?;
        if id.as_str().is_none_or(|id| !valid_component(id)) {
            return Err(policy_fault(
                "TypeError",
                format!("Invalid observation {name} identity"),
            ));
        }
        ids.push(id.as_str().unwrap_or_default().to_owned());
    }
    if !unique(&ids) {
        return Err(policy_fault(
            "TypeError",
            format!("Duplicate observation {name} identity"),
        ));
    }
    Ok(json!(ids))
}

fn valid_component(id: &str) -> bool {
    let mut bytes = id.bytes();
    id.len() <= 64
        && bytes.next().is_some_and(|first| first.is_ascii_alphanumeric())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
}
