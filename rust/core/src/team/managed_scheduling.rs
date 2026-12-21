//! Managed dependency selection and write-scope admission.

use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};
use std::collections::HashSet;

pub(super) fn dependencies(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let mut seen = HashSet::new();
    let mut names = Vec::new();
    for index in 0..input.as_u64().unwrap_or_default() {
        let name = host("validate", json!(index))?;
        if host("exists", name.clone())? != true {
            let name = name.as_str().unwrap_or_default();
            return Err(Fault::new(
                "Error",
                format!("unknown dependency '{name}'; a worker can only depend on one that already exists"),
            ));
        }
        if seen.insert(name.clone()) {
            names.push(name);
        }
    }
    Ok(json!(names))
}

pub(super) fn scopes(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let policy = input.get("policy").and_then(Value::as_str).unwrap_or("reject");
    if policy == "off" || input.get("empty") == Some(&Value::Bool(true)) {
        return Ok(json!([]));
    }
    let name = input.get("name").and_then(Value::as_str).unwrap_or_default();
    let ancestors = ancestors(host)?;
    let mut warnings = Vec::new();
    let count = host("workers", Value::Null)?.as_u64().unwrap_or_default();
    for index in 0..count {
        let index = json!(index);
        let worker = host("candidate", index.clone())?;
        let kind = worker.get("kind").and_then(Value::as_str);
        let other = worker.get("name").and_then(Value::as_str).unwrap_or_default();
        if kind == Some("preparing") && other == name {
            continue;
        }
        if kind == Some("worker") {
            let active = worker.get("active") == Some(&Value::Bool(true));
            if (!active && host("working", index.clone())? != true)
                || worker
                    .get("id")
                    .and_then(Value::as_u64)
                    .is_some_and(|id| ancestors.contains(&id))
            {
                continue;
            }
        }
        let conflicts = host("conflicts", index)?;
        let conflicts = conflicts
            .as_array()
            .map(|values| values.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
            .unwrap_or_default();
        if conflicts.is_empty() {
            continue;
        }
        let detail = format!("'{other}' also writes {conflicts}");
        if policy == "reject" {
            return Err(Fault::new(
                "Error",
                format!(
                    "worker '{name}' would write files another running worker writes: {detail}. \
                 Add '{other}' to dependsOn so it runs after, or narrow the scopes \
                 — or omit writes entirely if this worker only reads."
                ),
            ));
        }
        warnings.push(detail);
    }
    Ok(json!(warnings))
}

fn ancestors(host: &mut Effect<'_>) -> Result<HashSet<u64>, Fault> {
    let mut work = ids(host("roots", Value::Null)?);
    let mut seen = HashSet::new();
    while let Some(id) = work.pop() {
        if seen.insert(id) {
            work.extend(ids(host("edges", json!(id))?));
        }
    }
    Ok(seen)
}

fn ids(value: Value) -> Vec<u64> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_u64)
        .collect()
}

pub(super) fn working(host: &mut Effect<'_>) -> Result<Value, Fault> {
    for fact in ["running", "draining", "inputs", "roster"] {
        if host(fact, Value::Null)? == true {
            return Ok(json!(true));
        }
    }
    Ok(json!(false))
}
