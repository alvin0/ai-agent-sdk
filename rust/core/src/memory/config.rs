//! Limits and admission for configured durable memory seeds.

pub(crate) mod seeds;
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

/// An omitted render budget uses the default, even if a session specified a different injection limit.
pub(crate) fn render_budget(input: Option<f64>) -> Result<f64, String> {
    let value = input.unwrap_or_else(|| f64::from(DEFAULT_INJECTED));
    check_injected(value, "render maxChars")?;
    Ok(value)
}

pub(crate) fn check_injected(value: f64, label: &str) -> Result<(), String> {
    if value < 256.0 || value.fract() != 0.0 {
        return Err(format!("agent memory {label} must be an integer >= 256"));
    }
    Ok(())
}

fn injected_limit(value: f64, label: &str) -> PolicyResult {
    check_injected(value, label).map_err(range)?;
    Ok(Value::Null)
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn seed(limits: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let max_items = get_number(limits, "maxItems");
    let max_item_chars = get_number(limits, "maxItemChars");
    let max_chars = get_number(limits, "maxStoredChars");
    let mut plan = seeds::Budget::new([max_items, max_item_chars, max_chars]);
    loop {
        let row = host("next", Value::Null)?;
        if row.is_null() {
            break;
        }
        let id = plan.reserve(row.as_str()).map_err(seed_fault)?;
        let chars = number(&host("chars", Value::Null)?);
        plan.add(&id, chars).map_err(seed_fault)?;
        host("capture", Value::Null)?;
    }
    plan.finish().map_err(seed_fault)?;
    Ok(Value::Null)
}

fn seed_fault(reason: seeds::Rejection) -> Value {
    match reason {
        seeds::Rejection::Duplicate(message) => policy_fault("TypeError", message),
        seeds::Rejection::Limit(message) => range(message),
    }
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
    Ok(json!(record_key(namespace, agent, conversation)))
}

pub(crate) fn record_key<N, I>(namespace: N, agent: I, conversation: I) -> (&'static str, u8, N, I, I) {
    ("ai-agent-sdk-memory", 1, namespace, agent, conversation)
}

pub(crate) const SCOPE_BYTES: usize = 8_192;
pub(crate) const BINDING_BYTES: usize = 256;

pub(crate) fn valid_identity(value: &str, bytes: usize) -> bool {
    !value.is_empty() && bytes <= SCOPE_BYTES
}

fn identity(host: &mut PolicyEffect<'_>, kind: &str) -> PolicyResult {
    let facts = host(kind, Value::Null)?;
    let value = facts.get(0).cloned().unwrap_or_default();
    let bytes = facts
        .get(1)
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok());
    if value
        .as_str()
        .zip(bytes)
        .is_some_and(|(id, bytes)| valid_identity(id, bytes))
    {
        Ok(value)
    } else {
        Err(policy_fault("TypeError", "Memory key identity is invalid"))
    }
}
