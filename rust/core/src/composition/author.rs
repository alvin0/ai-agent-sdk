use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};
use serde_json::{Value, json};

pub(crate) const MODEL_ERROR: &str = "Agent model must be a string, a model target object, or omitted";

pub(crate) fn runtime(kind: &str) -> Result<bool, &'static str> {
    match kind {
        "missing" | "string" => Ok(false),
        "object" => Ok(true),
        _ => Err(MODEL_ERROR),
    }
}

pub(super) fn route(host: &mut PolicyEffect<'_>) -> PolicyResult {
    let fact = host("modelKind", Value::Null)?;
    runtime(fact.as_str().unwrap_or_default())
        .map(|runtime| if runtime { json!("runtime") } else { json!("advanced") })
        .map_err(|error| policy_fault("TypeError", error))
}
