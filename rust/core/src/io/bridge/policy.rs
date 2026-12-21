//! Call-local synchronous effects for SDK APIs that cannot yield.

use super::PolicyReply;
use crate::js_json_utf16;
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Debug, Serialize)]
pub struct Fault {
    pub name: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handle: Option<u32>,
}

impl Fault {
    pub fn new(name: &'static str, message: impl Into<String>) -> Self {
        Self {
            name,
            message: message.into(),
            handle: None,
        }
    }
}

impl std::fmt::Display for Fault {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.name, self.message)
    }
}

impl std::error::Error for Fault {}

pub type Effect<'a> = dyn FnMut(&str, Value) -> Result<Value, Fault> + 'a;

pub fn binding(
    input: &str,
    run: impl FnOnce(&Value, &mut Effect<'_>) -> Result<Value, Fault>,
    mut effect: impl FnMut(&str, String) -> Result<String, String>,
) -> serde_json::Result<String> {
    let input = serde_json::from_str(&crate::js_json_utf16::encode(input))?;
    let reply = run(&input, &mut |kind, payload| {
        let raw = effect(kind, crate::js_json_utf16::decode_with(payload.to_string(), false))
            .map_err(|error| Fault::new("Error", error))?;
        let mut reply: Value = serde_json::from_str(&crate::js_json_utf16::encode(&raw))
            .map_err(|error| Fault::new("Error", error.to_string()))?;
        if let Some(handle) = reply.get("throw").and_then(Value::as_u64) {
            return Err(Fault {
                handle: u32::try_from(handle).ok(),
                ..Fault::new("Error", "Host effect failed")
            });
        }
        Ok(reply.get_mut("value").map_or(Value::Null, Value::take))
    });
    let output = PolicyReply::from(reply.map_err(|fault| match fault.name {
        "CONTEXT_SECTION_INVALID" | "RUN_ADDITIONAL_INSTRUCTIONS_INVALID" | "SKILL_REFERENCE_INVALID" => {
            json!({"name":"AgentSdkError","message":fault.message,"code":fault.name})
        }
        _ => json!(fault),
    }));
    Ok(crate::js_json_utf16::decode_with(
        serde_json::to_string(&output)?,
        false,
    ))
}

pub type PolicyResult = Result<Value, Value>;
pub type PolicyEffect<'a> = dyn FnMut(&str, Value) -> PolicyResult + 'a;

pub fn policy_fault(name: &str, message: impl Into<String>) -> Value {
    json!({ "name": name, "message": message.into() })
}

pub fn run_policy(
    operation: &str,
    input: &str,
    mut effect: impl FnMut(&str, &str) -> Result<String, String>,
    policy: impl FnOnce(&str, &Value, &mut PolicyEffect<'_>) -> PolicyResult,
) -> serde_json::Result<String> {
    let input = serde_json::from_str(&js_json_utf16::encode(input))?;
    let reply = policy(operation, &input, &mut |kind, payload| {
        let payload = js_json_utf16::decode_with(payload.to_string(), true);
        let reply = effect(kind, &payload).map_err(|error| policy_fault("Error", error))?;
        let mut reply: Value = serde_json::from_str(&js_json_utf16::encode(&reply))
            .map_err(|error| policy_fault("Error", error.to_string()))?;
        if let Some(handle) = reply.get("handle") {
            return Err(json!({ "handle": handle }));
        }
        Ok(reply.get_mut("value").map_or(Value::Null, Value::take))
    });
    Ok(js_json_utf16::decode_with(serde_json::to_string(&reply)?, true))
}
