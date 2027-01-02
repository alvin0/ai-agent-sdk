use super::{Fields, Options, invalid, put};
use crate::io::bridge::{PolicyEffect, PolicyResult};
use crate::memory::config::{BINDING_BYTES, SCOPE_BYTES};
use crate::run_engine::agent::{MEMORY_STORE_API_VERSION, MEMORY_STORE_KIND};
use serde_json::{Value, json};

pub(in crate::composition) fn store(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let mut options = Options { host };
    if input.get("context") == Some(&Value::Bool(true)) {
        let kind = options.read(1, "kind", true)?;
        if options.value(kind)? != MEMORY_STORE_KIND {
            return Err(fault("MEMORY_STORE_KIND_MISMATCH", "Memory store kind is unsupported"));
        }
        let version = options.read(1, "apiVersion", true)?;
        if options.value(version)? != MEMORY_STORE_API_VERSION {
            return Err(fault(
                "MEMORY_STORE_API_UNSUPPORTED",
                "Memory store API version is unsupported",
            ));
        }
    }
    let mut fields = Fields::new();
    for (key, value) in [
        ("kind", json!(MEMORY_STORE_KIND)),
        ("apiVersion", json!(MEMORY_STORE_API_VERSION)),
    ] {
        put(&mut fields, key, options.slot("literal", value)?);
    }
    put(&mut fields, "id", text(&mut options, 1, "id", BINDING_BYTES)?);
    for key in ["load", "commit"] {
        put(&mut fields, key, options.capture(key, 0, 1)?);
    }
    options.record(fields)
}

pub(in crate::composition) fn binding(host: &mut PolicyEffect<'_>) -> PolicyResult {
    let mut options = Options { host };
    options.keys(1, &["store", "bindingId", "scope", "requirement"], "Unsupported field")?;
    let store = options.read(1, "store", true)?;
    let store = options.capture("store", store, 1)?;
    let id = text(&mut options, 1, "bindingId", BINDING_BYTES)?;
    let requirement = options.read(1, "requirement", true)?;
    if !matches!(options.value(requirement)?.as_str(), Some("required" | "best-effort")) {
        return Err(invalid("Memory binding is invalid"));
    }
    let scope = options.read(1, "scope", true)?;
    let scope = capture_scope(&mut options, scope)?;
    options.record(fields([
        ("store", store),
        ("bindingId", id),
        ("scope", scope),
        ("requirement", requirement),
    ]))
}

fn capture_scope(options: &mut Options<'_, '_>, source: u64) -> Result<u64, Value> {
    let kind = options.read(source, "kind", true)?;
    let fields = match options.value(kind)?.as_str() {
        Some("conversation") => {
            options.keys(source, &["kind", "namespace"], "Unsupported field")?;
            let namespace = text(options, source, "namespace", SCOPE_BYTES)?;
            fields([("kind", kind), ("namespace", namespace)])
        }
        Some("fixed") => {
            options.keys(source, &["kind", "key", "sharedAcrossSessions"], "Unsupported field")?;
            let sharing = options.read(source, "sharedAcrossSessions", true)?;
            if options.value(sharing)? != true {
                return Err(fault(
                    crate::run_engine::agent::MemoryErrorCode::InvalidScope.code(),
                    "Fixed memory scope requires explicit cross-session sharing",
                ));
            }
            let key = text(options, source, "key", SCOPE_BYTES)?;
            fields([("kind", kind), ("key", key), ("sharedAcrossSessions", sharing)])
        }
        _ => {
            return Err(fault(
                crate::run_engine::agent::MemoryErrorCode::InvalidScope.code(),
                "Memory scope is invalid",
            ));
        }
    };
    options.slot("record", Value::Object(fields))
}

fn fields<const N: usize>(properties: [(&str, u64); N]) -> Fields {
    properties
        .into_iter()
        .map(|(key, slot)| (key.to_owned(), json!(slot)))
        .collect()
}

fn text(options: &mut Options<'_, '_>, source: u64, key: &str, maximum: usize) -> Result<u64, Value> {
    let slot = options.read(source, key, true)?;
    if crate::composition::bounded_text(&options.value(slot)?, maximum).is_none() {
        return Err(invalid("Invalid bounded composition text"));
    }
    Ok(slot)
}

fn fault(code: &str, message: &str) -> Value {
    json!({"name": "AgentSdkError", "code": code, "message": message})
}
