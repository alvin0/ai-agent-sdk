//! Tool-pairing effects for live message objects with caller-defined getters.
use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};
use std::collections::HashSet;

pub fn normalize(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let scanned = host("scan", Value::Null)?;
    let mut calls = HashSet::new();
    let mut answered = HashSet::new();
    for [kind, id] in scanned.as_array().map_or(&[][..], Vec::as_slice).as_chunks::<2>().0 {
        let Some(id) = id.as_u64() else { continue };
        if kind.as_u64() == Some(0) {
            calls.insert(id);
        } else if calls.contains(&id) {
            answered.insert(id);
        }
    }
    let mut seen = HashSet::new();
    loop {
        let source = host("next", Value::Null)?;
        if source.is_null() {
            break;
        }
        if source.as_u64().is_some_and(|id| !seen.contains(&id)) {
            continue;
        }
        if host("accept", Value::Null)?.as_bool() != Some(true) {
            continue;
        }
        while let Some(id) = host("call", Value::Null)?.as_u64() {
            seen.insert(id);
            if !answered.contains(&id) {
                host("interrupt", json!(id))?;
            }
        }
    }
    Ok(Value::Null)
}
