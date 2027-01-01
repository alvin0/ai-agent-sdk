use super::{Fault, Host};
use crate::provider_http::bounds::BodyFailure;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Limits {
    pub(crate) max_object_fields: usize,
    pub(crate) max_array_items: usize,
    pub(crate) max_depth: usize,
    pub(crate) max_nodes: usize,
    pub(crate) max_key_bytes: usize,
    pub(crate) max_bytes: usize,
}

impl Limits {
    pub(crate) fn accepts(self, value: &Value) -> bool {
        self.check(value, false).is_ok()
    }

    fn check(self, value: &Value, object: bool) -> Result<(), BodyFailure> {
        let max = self.max_bytes;
        Snapshot {
            limits: self,
            nodes: 0,
            seen: HashSet::new(),
        }
        .validate_json(value, 0)
        .map_err(|err| BodyFailure::snapshot(Some(&err.message)))?;
        if object && !value.is_object() {
            return Err(BodyFailure::Invalid);
        }
        let mut text = String::new();
        crate::js_json::write_value(value, &mut text, crate::js_json::js_number);
        if text.len() > max {
            return Err(BodyFailure::Bytes);
        }
        Ok(())
    }
}

// The generic snapshot uses null for undefined array slots. They require
// the ordered descriptor path, which reports the precise validation error.
#[cfg(feature = "js-glue")]
pub(crate) fn fits_plain(input: &str, limits: Value) -> bool {
    let Ok(limits) = serde_json::from_value::<Limits>(limits) else {
        return false;
    };
    if input.len() > limits.max_bytes {
        return false;
    }
    let Ok(value) = crate::js_json_utf16::from_host::<Value>(input) else {
        return false;
    };
    fn defined(v: &Value) -> bool {
        match v {
            Value::Array(items) => items.iter().all(defined),
            Value::Object(fields) => fields.values().all(defined),
            _ => !v.is_null(),
        }
    }
    value.is_object()
        && defined(&value)
        && Snapshot {
            limits,
            nodes: 0,
            seen: HashSet::new(),
        }
        .validate_json(&value, 0)
        .is_ok()
}

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let value = input.get(0).unwrap_or(&Value::Null);
    let other = input.get(1).unwrap_or(&Value::Null);
    let handles = input.get(2) == Some(&Value::Bool(true));
    if operation == "mergeBody" {
        return if handles {
            merge_handles(value, other, host)
        } else {
            Ok(merge_json(value, other))
        };
    }
    let limits = serde_json::from_value(other.clone()).map_err(|error| Fault::type_error(error.to_string()))?;
    let mut snapshot = Snapshot {
        limits,
        nodes: 0,
        seen: HashSet::new(),
    };
    let (result, object, bytes) = if handles {
        let (result, object) = snapshot.clone_handle(value, 0, host)?;
        let bytes = if object {
            host.call("encodedBytes", result.clone())?.as_u64()
        } else {
            None
        };
        (result, object, bytes)
    } else {
        snapshot.validate_json(value, 0)?;
        (value.clone(), value.is_object(), Some(value.to_string().len() as u64))
    };
    if !object {
        return Err(Fault::type_error("Expected a JSON object"));
    }
    if bytes.is_some_and(|n| n > snapshot.limits.max_bytes as u64) {
        return Err(Fault::type_error("JSON data exceeds its byte bound"));
    }
    Ok(result)
}

fn merge_json(base: &Value, overrides: &Value) -> Value {
    let mut result = if base.is_object() { base.clone() } else { json!({}) };
    if let Some(fields) = overrides.as_object() {
        overlay(&mut result, fields);
    }
    result
}

enum Change<T> {
    Delete,
    Recurse(T),
    Assign,
}

fn change<T, E>(null: bool, existing: impl FnOnce() -> Result<Option<T>, E>) -> Result<Change<T>, E> {
    if null {
        return Ok(Change::Delete);
    }
    Ok(match existing()? {
        Some(previous) => Change::Recurse(previous),
        None => Change::Assign,
    })
}

pub(in crate::provider_http) fn overlay(base: &mut Value, fields: &serde_json::Map<String, Value>) {
    if !base.is_object() {
        *base = json!({});
    }
    let Some(target) = base.as_object_mut() else { return };
    for (key, value) in fields {
        let incoming = value.as_object();
        let Ok(update) = change(value.is_null(), || {
            let pair = target.get_mut(key).filter(|old| old.is_object()).zip(incoming);
            Ok::<_, std::convert::Infallible>(pair)
        });
        match update {
            Change::Delete => {
                target.remove(key);
            }
            Change::Recurse((previous, nested)) => overlay(previous, nested),
            Change::Assign => {
                target.insert(key.clone(), value.clone());
            }
        }
    }
}

fn merge_handles(base: &Value, overrides: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let target = if host.call("plain", base.clone())? == true {
        host.call("spread", base.clone())?
    } else {
        host.call("empty", Value::Null)?
    };
    let entries = host.call("enumerate", overrides.clone())?;
    for entry in entries.as_array().into_iter().flatten() {
        let key = entry.get(0).cloned().unwrap_or_default();
        let value = entry.get(1).cloned().unwrap_or_default();
        let update = change(entry.get(2) == Some(&Value::Bool(true)), || {
            let previous = host.call("property", json!([target, key]))?;
            let plain = host.call("plain", value.clone())? == true && host.call("plain", previous.clone())? == true;
            Ok::<_, Fault>(plain.then_some(previous))
        })?;
        let next = match update {
            Change::Delete => {
                host.call("delete", json!([target, key]))?;
                continue;
            }
            Change::Recurse(previous) => merge_handles(&previous, &value, host)?,
            Change::Assign => value,
        };
        host.call("assign", json!([target, key, next]))?;
    }
    Ok(target)
}

pub(in crate::provider_http) fn runtime_body(value: &Value, bytes: usize) -> Result<(), BodyFailure> {
    use crate::provider_http::bounds;
    let limits = Limits {
        max_depth: bounds::MAX_DEPTH,
        max_nodes: bounds::MAX_NODES,
        max_object_fields: bounds::MAX_ITEMS,
        max_array_items: bounds::MAX_ITEMS,
        max_key_bytes: bounds::MAX_KEY_BYTES,
        max_bytes: bytes,
    };
    limits.check(value, true)
}

struct Snapshot {
    limits: Limits,
    nodes: usize,
    seen: HashSet<u64>,
}

impl Snapshot {
    fn enter(&mut self, depth: usize) -> Result<(), Fault> {
        self.nodes += 1;
        if self.nodes > self.limits.max_nodes || depth > self.limits.max_depth {
            return Err(Fault::type_error("JSON data exceeds its structural bound"));
        }
        Ok(())
    }

    fn array_size(&self, size: Option<u64>) -> Result<u64, Fault> {
        size.filter(|size| *size <= self.limits.max_array_items as u64)
            .ok_or_else(|| Fault::type_error("JSON array exceeds its item bound"))
    }

    fn field_count(&self, size: usize, has_symbols: bool) -> Result<(), Fault> {
        if has_symbols || size > self.limits.max_object_fields {
            return Err(Fault::type_error("JSON object exceeds its field bound"));
        }
        Ok(())
    }

    fn key_size(&self, size: u64) -> Result<(), Fault> {
        if size > self.limits.max_key_bytes as u64 {
            return Err(Fault::type_error("JSON object key exceeds its byte bound"));
        }
        Ok(())
    }

    fn validate_json(&mut self, value: &Value, depth: usize) -> Result<(), Fault> {
        self.enter(depth)?;
        if let Some(fields) = value.as_object() {
            self.field_count(fields.len(), false)?;
            for (key, value) in fields {
                self.key_size(key.len() as u64)?;
                self.validate_json(value, depth + 1)?;
            }
        } else if let Some(items) = value.as_array() {
            self.array_size(Some(items.len() as u64))?;
            for value in items {
                self.validate_json(value, depth + 1)?;
            }
        }
        Ok(())
    }

    fn clone_handle(&mut self, value: &Value, depth: usize, host: &mut Host<'_>) -> Result<(Value, bool), Fault> {
        self.enter(depth)?;
        let kind = host.call("kind", value.clone())?;
        self.clone_described((value, depth), &kind, host)
    }

    fn clone_described(
        &mut self,
        (value, depth): (&Value, usize),
        kind: &Value,
        host: &mut Host<'_>,
    ) -> Result<(Value, bool), Fault> {
        let kind = kind.as_str().unwrap_or_default();
        match kind {
            "invalid-number" => Err(Fault::type_error("JSON number must be finite")),
            "unsupported" => Err(Fault::type_error("JSON data contains an unsupported value")),
            "non-plain" => Err(Fault::type_error("JSON object must be plain")),
            "array" | "object" => self.clone_container(value, (kind == "array", depth), host),
            _ => Ok((value.clone(), false)),
        }
    }

    fn clone_container(
        &mut self,
        value: &Value,
        (array, depth): (bool, usize),
        host: &mut Host<'_>,
    ) -> Result<(Value, bool), Fault> {
        let id = value
            .as_u64()
            .ok_or_else(|| Fault::type_error("Invalid JSON data handle"))?;
        if !self.seen.insert(id) {
            return Err(Fault::type_error("JSON data is cyclic"));
        }
        let result = if array {
            self.clone_array(value, depth, host)?
        } else {
            self.clone_object(value, depth, host)?
        };
        self.seen.remove(&id);
        Ok((result, !array))
    }

    fn clone_array(&mut self, value: &Value, depth: usize, host: &mut Host<'_>) -> Result<Value, Fault> {
        let length = host.call("arrayLength", value.clone())?;
        let length = self.array_size(length.as_u64())?;
        let keys = (0..length).map(|index| (json!(index), 0));
        let items = self.clone_children((value, true, depth + 1), keys, host)?;
        host.call("freezeArray", Value::Array(items))
    }

    fn clone_object(&mut self, value: &Value, depth: usize, host: &mut Host<'_>) -> Result<Value, Fault> {
        let keys = host.call("fields", value.clone())?;
        let keys = keys.as_array().map_or(&[][..], Vec::as_slice);
        self.field_count(keys.len(), keys.iter().any(Value::is_null))?;
        let keys = keys.iter().map(|key| {
            let bytes = key.get(1).and_then(Value::as_u64).unwrap_or_default();
            (key.get(0).cloned().unwrap_or_default(), bytes)
        });
        let fields = self.clone_children((value, false, depth + 1), keys, host)?;
        host.call("freezeObject", Value::Array(fields))
    }

    fn clone_children(
        &mut self,
        (parent, array, depth): (&Value, bool, usize),
        mut keys: impl Iterator<Item = (Value, u64)> + Clone,
        host: &mut Host<'_>,
    ) -> Result<Vec<Value>, Fault> {
        let single = if array { "arrayItem" } else { "objectItem" };
        let slot = |key, child| if array { child } else { Value::Array(vec![key, child]) };
        let mut output = Vec::new();
        let mut batch_size = 8;
        while let Some((key, bytes)) = keys.clone().next() {
            self.key_size(bytes)?;
            let room = self.limits.max_nodes.saturating_sub(self.nodes);
            if depth > self.limits.max_depth || room == 0 {
                // Preserve descriptor errors at the first child beyond the bound.
                host.call(single, json!([parent, key]))?;
                self.enter(depth)?;
            }
            let batch: Vec<_> = keys
                .clone()
                .take(room.min(batch_size))
                .take_while(|(_, bytes)| *bytes <= self.limits.max_key_bytes as u64)
                .map(|(key, _)| key)
                .collect();
            let requested = batch.len();
            let request = Value::Array(vec![parent.clone(), Value::Bool(array), Value::Array(batch)]);
            let reply = host.call("children", request)?;
            let rows = reply
                .as_array()
                .filter(|rows| !rows.is_empty() && rows.len() <= requested)
                .ok_or_else(|| Fault::type_error("Invalid JSON child batch"))?;
            // Composite children are handled individually. Avoid repeatedly
            // encoding lookahead when a container holds a run of other containers.
            batch_size = if rows.last().and_then(|row| row.get(1)).and_then(Value::as_str) == Some("primitive") {
                (batch_size * 2).min(32)
            } else {
                1
            };
            for (row, (key, _)) in rows.iter().zip(&mut keys) {
                self.enter(depth)?;
                let child = row.get(0).unwrap_or(&Value::Null);
                let kind = row.get(1).unwrap_or(&Value::Null);
                let (child, _) = self.clone_described((child, depth), kind, host)?;
                output.push(slot(key, child));
            }
        }
        Ok(output)
    }
}
