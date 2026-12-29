use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Selection {
    #[serde(default)]
    max_items: Value,
    #[serde(default)]
    max_bytes: Value,
    #[serde(default)]
    content: Value,
    envelope: u64,
    events: Vec<Row>,
    records: Vec<Row>,
}

#[derive(Deserialize)]
struct Row {
    id: String,
    bytes: u64,
}

struct Budget {
    used: u64,
    max: u64,
}

impl Budget {
    fn list(&mut self, rows: impl Iterator<Item = Result<Row, Value>>) -> Result<Vec<String>, Value> {
        let mut ids = Vec::new();
        for row in rows {
            let Row { id, bytes } = row?;
            self.used = self
                .used
                .saturating_add(bytes)
                .saturating_add(u64::from(!ids.is_empty()));
            if self.used > self.max {
                return Err(invalid_batch());
            }
            ids.push(id);
        }
        Ok(ids)
    }
}

pub(super) fn batch(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let (events, records, max_bytes) = if input.is_null() {
        capture(host)?
    } else {
        selected(Selection::deserialize(input).map_err(|_| invalid_batch())?)?
    };
    if !unique(&events) || !unique(&records) {
        return Err(invalid_batch());
    }
    issue(host, max_bytes)
}

type Checked = (Vec<String>, Vec<String>, u64);

fn selected(items: Selection) -> Result<Checked, Value> {
    let limit = item_limit(items.max_items)?;
    let max = byte_limit(items.max_bytes)?;
    check_content(items.content)?;
    check_count(
        u64::try_from(items.events.len() + items.records.len()).map_err(|_| invalid_batch())?,
        limit,
    )?;
    let mut budget = Budget {
        used: items.envelope,
        max,
    };
    let events = budget.list(items.events.into_iter().map(Ok))?;
    let records = budget.list(items.records.into_iter().map(Ok))?;
    Ok((events, records, max))
}

// Caller-owned lists can throw. Stop capture at the first invalid option or over-budget row.
fn capture(host: &mut PolicyEffect<'_>) -> Result<Checked, Value> {
    let items = item_limit(host("option", json!("maxItems"))?)?;
    let max = byte_limit(host("option", json!("maxBytes"))?)?;
    let content = check_content(host("option", json!("content"))?)?;
    let counts = host("lists", json!(items))?;
    let events = counts.get(0).and_then(Value::as_u64).ok_or_else(invalid_batch)?;
    let records = counts.get(1).and_then(Value::as_u64).ok_or_else(invalid_batch)?;
    check_count(events.saturating_add(records), items)?;
    let used = host("envelope", Value::Null)?.as_u64().ok_or_else(invalid_batch)?;
    let mut budget = Budget { used, max };
    let mut read = |kind, index| {
        let row = host(kind, json!([index, content]))?;
        Row::deserialize(row).map_err(|_| invalid_batch())
    };
    let events = budget.list((0..events).map(|i| read("event", i)))?;
    let records = budget.list((0..records).map(|i| read("record", i)))?;
    Ok((events, records, max))
}

fn check_count(total: u64, items: u64) -> Result<(), Value> {
    if total == 0 || total > items {
        return Err(invalid_batch());
    }
    Ok(())
}

fn item_limit(value: Value) -> Result<u64, Value> {
    limit(value, 256, 4_096)
}

fn byte_limit(value: Value) -> Result<u64, Value> {
    limit(value, 524_288, 16_777_216)
}

fn check_content(content: Value) -> Result<Value, Value> {
    let content = if content.is_null() { json!("none") } else { content };
    if !matches!(content.as_str(), Some("none" | "metadata")) {
        return Err(invalid_batch());
    }
    Ok(content)
}

fn issue(host: &mut PolicyEffect<'_>, max_bytes: u64) -> PolicyResult {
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
