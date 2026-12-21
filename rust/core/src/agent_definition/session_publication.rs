use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};

#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn capture(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let failed = host("failed", Value::Null)? == Value::Bool(true);
    if !failed && host("auditFailed", Value::Null)? == Value::Bool(true) {
        host(
            "auditError",
            json!({
                "message": "audit observation checkpoint failed after run finalization",
                "code": "OBSERVABILITY_AUDIT_UNAVAILABLE",
            }),
        )?;
    }
    if host("failed", Value::Null)? == Value::Bool(true) {
        return host("failure", Value::Null);
    }
    let first = input.get("first").and_then(Value::as_u64).unwrap_or_default();
    let count = host("count", Value::Null)?.as_u64().unwrap_or_default();
    for index in (0..count).rev() {
        let entry = host("entry", json!(index))?;
        if entry.get("seq").and_then(Value::as_u64).is_some_and(|seq| seq >= first)
            && entry.get("kind").and_then(Value::as_str) == Some("assistant")
        {
            return host("response", json!(index));
        }
    }
    host("response", Value::Null)
}
