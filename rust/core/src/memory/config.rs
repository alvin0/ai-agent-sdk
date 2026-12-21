//! Limits and admission for configured durable memory seeds.

use std::collections::HashSet;

use serde_json::{Value, json};

use super::capacity::id_successor;
use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};

pub fn dispatch_config(operation: &str, input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    match operation {
        "limits" => limits(host),
        "injectedLimit" => injected_limit(number(input), "maxInjectedChars"),
        "renderLimit" => injected_limit(number(input), "render maxChars"),
        "seed" => seed(input, host),
        "objective" => super::objective::collect(input, host),
        "key" => key(host),
        _ => Err(policy_fault("TypeError", "Unknown memory policy operation")),
    }
}

pub(crate) const DEFAULT_LIMITS: [(&str, u32); 3] = [
    ("maxItems", 1024),
    ("maxItemChars", 65_536),
    ("maxStoredChars", 1_048_576),
];
#[cfg(feature = "js-glue")]
pub(crate) const DEFAULT_INJECTED: u32 = 12_000;

fn limits(host: &mut PolicyEffect<'_>) -> PolicyResult {
    let [max_items, max_item_chars, max_stored_chars] = read_limits(
        |key, fallback| host("limit", json!([key, fallback])).map(|v| number(&v)),
        range,
    )?;
    Ok(json!({ "maxItems": max_items, "maxItemChars": max_item_chars, "maxStoredChars": max_stored_chars }))
}

/// Both host bindings and the portable policy validate the same ordered fields.
/// The binding can keep numbers typed instead of round-tripping through JSON.
pub(crate) fn read_limits<E>(
    mut read: impl FnMut(&'static str, f64) -> Result<f64, E>,
    invalid: impl Fn(String) -> E,
) -> Result<[f64; 3], E> {
    let mut limits = [0.0; 3];
    for (field, (key, default)) in limits.iter_mut().zip(DEFAULT_LIMITS) {
        let value = read(key, f64::from(default))?;
        if !(1.0..=9_007_199_254_740_991.0).contains(&value) || value.fract() != 0.0 {
            return Err(invalid(format!("agent memory {key} must be a positive safe integer")));
        }
        *field = value;
    }
    if limits[1] > limits[2] {
        return Err(invalid(
            "agent memory maxItemChars must not exceed maxStoredChars".into(),
        ));
    }
    Ok(limits)
}

fn injected_limit(value: f64, label: &str) -> PolicyResult {
    if value < 256.0 || value.fract() != 0.0 {
        return Err(range(format!("agent memory {label} must be an integer >= 256")));
    }
    Ok(Value::Null)
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn seed(limits: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let max_items = get_number(limits, "maxItems");
    let max_item_chars = get_number(limits, "maxItemChars");
    let max_chars = get_number(limits, "maxStoredChars");
    let mut ids = HashSet::new();
    let mut next: f64 = 1.0;
    let mut stored = 0.0;
    loop {
        let row = host("next", Value::Null)?;
        if row.is_null() {
            break;
        }
        let id = row.as_str().map_or_else(
            || {
                let id = format!("memory-{next}");
                next += 1.0;
                id
            },
            str::to_owned,
        );
        if let Some(successor) = id_successor(&id) {
            next = next.max(successor);
        }
        if ids.contains(&id) {
            return Err(policy_fault(
                "TypeError",
                format!("duplicate agent memory seed id '{id}'"),
            ));
        }
        let chars = number(&host("chars", Value::Null)?);
        if chars > max_item_chars {
            return Err(range(format!(
                "agent memory seed '{id}' exceeds the {max_item_chars}-character limit"
            )));
        }
        stored += chars;
        if stored > max_chars {
            return Err(range(format!(
                "agent memory seed exceeds the {max_chars}-character limit"
            )));
        }
        host("capture", Value::Null)?;
        ids.insert(id);
    }
    if f64::from(u32::try_from(ids.len()).unwrap_or(u32::MAX)) > max_items {
        return Err(range(format!("agent memory seed exceeds the {max_items}-item limit")));
    }
    Ok(Value::Null)
}

fn get_number(value: &Value, key: &str) -> f64 {
    value.get(key).map_or(f64::NAN, number)
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap_or(f64::NAN)
}

fn range(message: impl Into<String>) -> Value {
    policy_fault("RangeError", message)
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn key(host: &mut PolicyEffect<'_>) -> PolicyResult {
    if host("scopeKind", Value::Null)?.as_str() == Some("fixed") {
        return host("fixedKey", Value::Null);
    }
    let agent = identity(host, "agent")?;
    let conversation = identity(host, "conversation")?;
    let namespace = host("namespace", Value::Null)?;
    Ok(json!(["ai-agent-sdk-memory", 1, namespace, agent, conversation]))
}

fn identity(host: &mut PolicyEffect<'_>, kind: &str) -> PolicyResult {
    let facts = host(kind, Value::Null)?;
    let value = facts.get(0).cloned().unwrap_or_default();
    if value.as_str().is_some_and(|id| !id.is_empty())
        && facts.get(1).and_then(Value::as_u64).is_some_and(|bytes| bytes <= 8192)
    {
        Ok(value)
    } else {
        Err(policy_fault("TypeError", "Memory key identity is invalid"))
    }
}
