//! Atomic reservations and ordered dispatch for managed worker batches.

use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};
use std::collections::HashSet;

use super::policy::batch_admission;

pub(super) fn reserve(count: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let count = count.as_u64().unwrap_or_default();
    let admission = batch_admission(&json!(count), host)?;
    let free = admission.get("free").and_then(Value::as_u64).unwrap_or_default();
    if admission.get("canAdmit") == Some(&Value::Bool(false)) {
        reject(host, count, "capacity", "TEAM_BATCH_QUEUE_LIMIT")?;
        let queued = host("queued", Value::Null)?;
        let max_workers = host("maxWorkers", Value::Null)?;
        let max_queued = host("maxQueued", Value::Null)?;
        return Err(Fault::new(
            "Error",
            format!(
                "spawn_agents queue overflow: {free} free slots, {queued} queued \
             (maxWorkers={max_workers}, maxQueued={max_queued}); requested {count}"
            ),
        ));
    }

    let names = match resolve(host, count) {
        Ok(names) => names,
        Err(error) => {
            reject(host, count, "invalid", "TEAM_SPAWN_INVALID")?;
            return Err(error);
        }
    };
    if let Err(error) = check(host, &names) {
        reject(host, count, "duplicate", "TEAM_WORKER_ALREADY_EXISTS")?;
        return Err(error);
    }

    for index in 0..count {
        host("prepare", json!({ "index": index, "queued": index >= free }))?;
    }
    if let Err(error) = validate(host, count, &names) {
        let rejected = reject(host, count, "invalid", "TEAM_SPAWN_INVALID");
        for index in 0..count {
            host("finish", json!(index))?;
        }
        rejected?;
        return Err(error);
    }
    Ok(json!((0..count).map(|index| index >= free).collect::<Vec<_>>()))
}

fn resolve(host: &mut Effect<'_>, count: u64) -> Result<Vec<Value>, Fault> {
    host("collectNames", Value::Null)?;
    (0..count).map(|index| host("resolve", json!(index))).collect()
}

fn check(host: &mut Effect<'_>, names: &[Value]) -> Result<(), Fault> {
    let mut seen = HashSet::new();
    for (index, name) in names.iter().enumerate() {
        host("check", json!(index))?;
        if !seen.insert(name.as_str()) {
            return Err(Fault::new(
                "Error",
                format!("duplicate batch worker '{}'", name.as_str().unwrap_or_default()),
            ));
        }
    }
    Ok(())
}

fn validate(host: &mut Effect<'_>, count: u64, names: &[Value]) -> Result<(), Fault> {
    for index in 0..count {
        host("warnings", json!(index))?;
    }
    host("reserved", json!(names))?;
    Ok(())
}

fn reject(host: &mut Effect<'_>, count: u64, reason: &str, code: &str) -> Result<(), Fault> {
    for index in 0..count {
        host("reject", json!({ "index": index, "reason": reason, "code": code }))?;
    }
    Ok(())
}

pub(super) fn settlement(input: &Value) -> Value {
    let completed = input.get("status").and_then(Value::as_str) == Some("completed");
    let cancelled = input.get("cancelled").and_then(Value::as_bool) == Some(true);
    let usable = completed && input.get("usable").and_then(Value::as_bool) == Some(true);
    let status = if completed {
        "completed"
    } else if cancelled {
        "cancelled"
    } else {
        "failed"
    };
    json!({ "status": status, "usable": usable })
}

pub(super) fn view(input: &Value) -> Value {
    let status = input.get("status").cloned().unwrap_or_else(|| {
        json!(if input.get("cancelled") == Some(&Value::Bool(true)) {
            "cancelled"
        } else {
            "failed"
        })
    });
    let mut view = serde_json::Map::from_iter([
        ("target".into(), input.get("target").cloned().unwrap_or(Value::Null)),
        ("status".into(), status),
    ]);
    if let Some(error) = input.get("error").and_then(Value::as_str) {
        view.insert("error".into(), json!(truncate(error, 1024)));
    }
    if let Some(warnings) = input
        .get("warnings")
        .and_then(Value::as_array)
        .filter(|items| !items.is_empty())
    {
        view.insert(
            "warnings".into(),
            json!(compact_worker_warnings(
                warnings.iter().take(4).filter_map(Value::as_str)
            )),
        );
    }
    json!(view)
}

pub(crate) fn compact_worker_warnings<'a>(warnings: impl Iterator<Item = &'a str>) -> Vec<String> {
    warnings.take(4).map(|warning| truncate(warning, 256)).collect()
}

pub(crate) fn compact_worker_error(message: &str) -> String {
    truncate(message, 1024)
}

fn truncate(text: &str, limit: usize) -> String {
    use crate::js_json_utf16::{text_size, units};
    if text_size(text).1 <= limit {
        return text.into();
    }
    const MARKER: &str = "\n… (truncated; read full result) …\n";
    let utf8 = String::from_utf16_lossy(&units(text));
    let remaining = limit - MARKER.len();
    let head = utf8.floor_char_boundary(remaining.div_ceil(2));
    let tail = utf8.ceil_char_boundary(utf8.len().saturating_sub(remaining / 2));
    let head = utf8
        .get(..head)
        .unwrap_or_default()
        .strip_prefix('\u{feff}')
        .unwrap_or_else(|| utf8.get(..head).unwrap_or_default());
    let tail = utf8.get(tail..).unwrap_or_default();
    let tail = tail.strip_prefix('\u{feff}').unwrap_or(tail);
    format!("{head}{MARKER}{tail}")
}
