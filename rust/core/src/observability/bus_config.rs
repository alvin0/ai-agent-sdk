use super::bus::{component_id, enum_value, limit};
use crate::io::bridge::sync_policy::{Fault, Host};
use serde_json::{Map, Value, json};
use std::collections::HashSet;

const LIMITS: [&str; 6] = [
    "maxQueueEvents",
    "maxQueueBytes",
    "maxBatchEvents",
    "maxBatchBytes",
    "flushTimeoutMs",
    "shutdownTimeoutMs",
];

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    match operation {
        "busOptions" => options(host),
        "busRegistrations" => registrations(input.as_str().unwrap_or_default(), host),
        "busProcessors" | "busRedactors" => components(operation, host),
        _ => Err(Fault::invalid("Unknown observation configuration operation")),
    }
}

fn read(host: &mut Host<'_>, field: &str) -> Result<Value, Fault> {
    host(field, Value::Null)
}

fn options(host: &mut Host<'_>) -> Result<Value, Fault> {
    enum_value(
        &read(host, "content")?,
        &["none", "metadata", "redacted", "full"],
        "invalid observation content policy",
    )?;
    enum_value(
        &read(host, "minimumLogLevel")?,
        &["trace", "debug", "info", "warn", "error", "fatal"],
        "invalid minimum log level",
    )?;
    read(host, "redactors")?;
    let mut options = Map::new();
    for field in ["content", "includeErrorStacks", "minimumLogLevel"] {
        options.insert(field.into(), read(host, field)?);
    }
    for name in LIMITS {
        let value = host("limit", json!(name))?;
        options.insert(name.into(), limit(&json!([name, value.get(0), value.get(1)]))?);
    }
    Ok(Value::Object(options))
}

fn registrations(mode: &str, host: &mut Host<'_>) -> Result<Value, Fault> {
    let mut seen = HashSet::new();
    while read(host, "next")? == Value::Bool(true) {
        let id = read(host, "id")?;
        let id = id.as_str().unwrap_or_default();
        reserve(&mut seen, id)?;
        exporter(mode, id, host)?;
    }
    if mode != "operational" {
        read(host, "restart")?;
        let mut durable = false;
        while read(host, "next")? == Value::Bool(true) {
            if read(host, "requirement")? == "required" && read(host, "boundary")? != "none" {
                durable = true;
                break;
            }
        }
        durability(mode, durable)?;
    }
    Ok(Value::Null)
}

fn exporter(mode: &str, id: &str, host: &mut Host<'_>) -> Result<(), Fault> {
    if read(host, "requirement")? != "required" && read(host, "requirement")? != "best-effort" {
        return Err(Fault::invalid(format!(
            "observation exporter {id} has an invalid requirement"
        )));
    }
    if !matches!(
        read(host, "boundary")?.as_str(),
        Some("none" | "local-durable" | "remote-acknowledged")
    ) {
        return Err(Fault::invalid(format!(
            "observation exporter {id} has an invalid boundary"
        )));
    }
    read(host, "captureSupported")?;
    if read(host, "hasExport")? != Value::Bool(true) {
        return Err(Fault::invalid(format!(
            "observation exporter {id} has no export function"
        )));
    }
    if read(host, "supportsBoundary")? != Value::Bool(true) {
        let boundary = read(host, "boundaryText")?;
        return Err(Fault::invalid(format!(
            "observation exporter {id} does not support {}",
            boundary.as_str().unwrap_or_default()
        )));
    }
    if mode == "operational" {
        requirement(mode, read(host, "requirement")? == "required")?;
    }
    Ok(())
}

pub(super) fn durability(mode: &str, durable: bool) -> Result<(), Fault> {
    if mode != "operational" && !durable {
        return Err(Fault::invalid(format!(
            "{mode} observability requires a durable required exporter"
        )));
    }
    Ok(())
}

pub(super) fn reserve(seen: &mut HashSet<String>, id: &str) -> Result<(), Fault> {
    if !component_id(id) {
        return Err(Fault::invalid(
            "observation exporter id must be a safe 1-64 character identifier",
        ));
    }
    if !seen.insert(id.to_owned()) {
        return Err(Fault::invalid(format!("duplicate observation exporter id: {id}")));
    }
    Ok(())
}

pub(super) fn requirement(mode: &str, required: bool) -> Result<(), Fault> {
    if mode == "operational" && required {
        return Err(Fault::invalid("operational observation exporters must be best-effort"));
    }
    Ok(())
}

fn components(operation: &str, host: &mut Host<'_>) -> Result<Value, Fault> {
    let processor = operation == "busProcessors";
    let mut seen = HashSet::new();
    while read(host, "next")? == Value::Bool(true) {
        let id = read(host, "id")?;
        let valid_id = id.as_str().is_some_and(component_id);
        let id = id.as_str().unwrap_or_default();
        if processor {
            check_processor(host, id, valid_id, &mut seen)?;
        } else {
            if !valid_id || read(host, "callable")? != Value::Bool(true) {
                return Err(Fault::invalid("invalid observation content redactor"));
            }
            if !seen.insert(id.to_owned()) {
                return Err(Fault::invalid(format!("duplicate observation redactor id: {id}")));
            }
        }
    }
    Ok(Value::Null)
}

fn check_processor(host: &mut Host<'_>, id: &str, valid: bool, seen: &mut HashSet<String>) -> Result<(), Fault> {
    if !valid {
        return Err(Fault::invalid("processor id must be a safe 1-64 character identifier"));
    }
    if seen.contains(id) {
        return Err(Fault::invalid(format!("duplicate observation processor id: {id}")));
    }
    if read(host, "callable")? != Value::Bool(true) {
        return Err(Fault::invalid(format!("observation processor {id} is invalid")));
    }
    seen.insert(id.to_owned());
    Ok(())
}
