use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};
use serde_json::Value;

pub(super) fn capture(host: &mut PolicyEffect<'_>) -> PolicyResult {
    host("object", Value::Null)?;
    host("schema", Value::Null)?;
    if host("parser", Value::Null)? != true {
        return Err(policy_fault(
            "TypeError",
            "structuredOutput schema requires a synchronous parser",
        ));
    }
    if host("format", Value::Null)? != true {
        return Err(policy_fault("TypeError", "structuredOutput requires JSON Schema"));
    }
    host("result", Value::Null)
}
