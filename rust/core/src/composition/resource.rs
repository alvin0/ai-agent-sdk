use std::collections::HashSet;

use serde_json::{Value, json};

use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};
use crate::js_json_utf16::units;
use crate::observation_keys::{SECRET, normalize_observation_key, observation_key_flags, redact_inline_secrets};

const FIELDS: [&str; 4] = ["serviceName", "serviceVersion", "environment", "attributes"];

pub(super) fn prepare(host: &mut PolicyEffect<'_>) -> PolicyResult {
    let keys = keys(host, &json!(0), FIELDS.len())?;
    if keys
        .iter()
        .any(|key| !key.as_str().is_some_and(|key| FIELDS.contains(&key)))
    {
        return Err(invalid());
    }
    let mut walker = Walker {
        host,
        ancestors: HashSet::new(),
        remaining: 4096,
    };
    let mut fields = Vec::new();
    for key in FIELDS {
        let slot = (walker.host)("read", json!([0, key, false]))?;
        if slot.is_null() {
            continue;
        }
        let descriptor = (walker.host)("describe", slot.clone())?;
        let slot = if key == "attributes" {
            if descriptor.get(0).and_then(Value::as_str) != Some("object") {
                return Err(invalid());
            }
            walker.value(slot, descriptor, 0)?
        } else {
            text(&descriptor)?;
            if super::bounded_text(descriptor.get(1).unwrap_or(&Value::Null), 128).is_none() {
                return Err(invalid());
            }
            slot
        };
        fields.push(json!([key, slot]));
    }
    let metadata = (walker.host)("object", json!([fields, false]))?;
    if (walker.host)("size", metadata.clone())?
        .as_u64()
        .is_none_or(|size| size > 16 * 1024)
    {
        return Err(invalid());
    }
    (walker.host)("publish", metadata)
}

struct Walker<'a, 'host> {
    host: &'a mut PolicyEffect<'host>,
    ancestors: HashSet<u64>,
    remaining: usize,
}

impl Walker<'_, '_> {
    fn value(&mut self, slot: Value, descriptor: Value, depth: usize) -> PolicyResult {
        if depth > 8 || self.remaining == 0 {
            return Err(invalid());
        }
        self.remaining -= 1;
        let kind = descriptor.get(0).and_then(Value::as_str).unwrap_or_default();
        match kind {
            "scalar" => Ok(slot),
            "text" => {
                text(&descriptor)?;
                Ok(slot)
            }
            "array" | "object" => self.container(&slot, &descriptor, depth),
            _ => Err(invalid()),
        }
    }

    fn container(&mut self, slot: &Value, descriptor: &Value, depth: usize) -> PolicyResult {
        let id = descriptor.get(1).and_then(Value::as_u64).ok_or_else(invalid)?;
        if !self.ancestors.insert(id) {
            return Err(invalid());
        }
        let result = if descriptor.get(0).is_some_and(|kind| kind == "array") {
            self.array(slot, depth)
        } else {
            self.object(slot, depth)
        };
        self.ancestors.remove(&id);
        result
    }

    fn array(&mut self, slot: &Value, depth: usize) -> PolicyResult {
        let length = (self.host)("length", slot.clone())?
            .as_u64()
            .filter(|len| *len <= 100)
            .ok_or_else(invalid)?;
        // Reflect every index before processing any of its values, as arrayData did.
        let entries = (0..length)
            .map(|index| (self.host)("read", json!([slot, index.to_string(), true])))
            .collect::<Result<Vec<_>, _>>()?;
        let mut values = Vec::new();
        for entry in entries {
            let descriptor = (self.host)("describe", entry.clone())?;
            values.push(self.value(entry, descriptor, depth + 1)?);
        }
        (self.host)("array", json!(values))
    }

    fn object(&mut self, slot: &Value, depth: usize) -> PolicyResult {
        let mut fields = Vec::new();
        for key in keys(self.host, slot, 64)? {
            if super::bounded_text(&key, 128).is_none_or(private_key) {
                return Err(invalid());
            }
            let entry = (self.host)("read", json!([slot, key, true]))?;
            let descriptor = (self.host)("describe", entry.clone())?;
            fields.push(json!([key, self.value(entry, descriptor, depth + 1)?]));
        }
        (self.host)("object", json!([fields, true]))
    }
}

fn keys(host: &mut PolicyEffect<'_>, slot: &Value, limit: usize) -> Result<Vec<Value>, Value> {
    match host("keys", json!([slot, limit]))? {
        Value::Array(keys) if keys.len() <= limit => Ok(keys),
        _ => Err(invalid()),
    }
}

fn text(descriptor: &Value) -> Result<(), Value> {
    let value = descriptor.get(1).and_then(Value::as_str).ok_or_else(invalid)?;
    let units = units(value);
    if units.len() > 2048 || redact_inline_secrets(&units).is_some_and(|redacted| redacted != units) {
        return Err(invalid());
    }
    Ok(())
}

fn private_key(key: &str) -> bool {
    let key = normalize_observation_key(key);
    observation_key_flags(&key) & SECRET != 0
        || matches!(
            key.as_str(),
            "prompt" | "completion" | "body" | "content" | "messages" | "path" | "filepath" | "cwd" | "directory"
        )
        || ["credential", "secret", "token"].iter().any(|part| key.contains(part))
}

fn invalid() -> Value {
    policy_fault("TypeError", "Observation delivery data is invalid")
}
