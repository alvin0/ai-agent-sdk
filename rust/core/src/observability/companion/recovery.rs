use crate::io::{AbortSignal, Host, HostError};
use serde_json::{Value, json};
use std::collections::HashMap;

/// Recover committed segments in filename order. Hosts retain each decoded record
/// at the index returned by the segment read effect.
pub async fn recover(host: &impl Host, runtime: bool, signal: &AbortSignal) -> Result<Value, HostError> {
    let names = host.call("journal.list", Value::Null, signal).await?;
    let mut names: Vec<&str> = names
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|name| name.ends_with(".jsonl"))
        .collect();
    names.sort_by(|left, right| left.encode_utf16().cmp(right.encode_utf16()));

    let mut payloads: HashMap<String, String> = HashMap::new();
    let mut records = Vec::new();
    let mut truncated = Vec::new();
    let mut quarantined = Vec::new();
    for name in names {
        let segment = host.call("journal.read", json!(name), signal).await?;
        if segment.get("truncated").and_then(Value::as_bool) == Some(true) {
            truncated.push(name);
        }
        let lines = segment
            .get("lines")
            .and_then(Value::as_array)
            .ok_or_else(|| HostError::Other("invalid journal segment response".into()))?;
        if let Some(failure) = corruption(lines, &payloads, runtime) {
            let fault = json!({ "name": name, "line": failure.line, "duplicate": failure.duplicate });
            if failure.line + 1 == lines.len() {
                quarantined.push(host.call("journal.quarantine", fault, signal).await?);
                continue;
            }
            host.call("journal.corrupt", fault, signal).await?;
            return Err(HostError::Other(
                "journal corruption handler returned unexpectedly".into(),
            ));
        }
        append_segment(lines, name, runtime, (&mut payloads, &mut records));
    }
    Ok(json!({ "records": records, "truncatedSegments": truncated, "quarantinedSegments": quarantined }))
}

fn append_segment(
    lines: &[Value],
    name: &str,
    runtime: bool,
    (payloads, records): (&mut HashMap<String, String>, &mut Vec<Value>),
) {
    for (index, line) in lines.iter().enumerate() {
        let Some((key, payload)) = record(line) else { continue };
        let value = if runtime { payload.to_owned() } else { String::new() };
        payloads.insert(key.to_owned(), value);
        records.push(json!([name, index]));
    }
}

struct Corruption {
    line: usize,
    duplicate: bool,
}

fn corruption(lines: &[Value], previous: &HashMap<String, String>, runtime: bool) -> Option<Corruption> {
    let mut seen = std::collections::HashSet::new();
    for (line, value) in lines.iter().enumerate() {
        let Some((key, payload)) = record(value) else {
            return Some(Corruption { line, duplicate: false });
        };
        let duplicate = if runtime {
            previous.get(key).is_some_and(|previous| previous != payload)
        } else {
            previous.contains_key(key) || !seen.insert(key)
        };
        if duplicate {
            return Some(Corruption { line, duplicate: true });
        }
    }
    None
}

fn record(value: &Value) -> Option<(&str, &str)> {
    Some((value.get("key")?.as_str()?, value.get("payload")?.as_str()?))
}
