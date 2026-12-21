use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};

fn budget(input: &Value, answered: bool) -> Value {
    let mut reason =
        json!({ "kind": "budget-exhausted", "budget": input.get("exhausted"), "forcedFinalAnswer": answered });
    if input.get("reserveTrigger").is_some_and(|value| value == true) {
        crate::provider_http::put(&mut reason, "trigger", json!("report-reserve"));
    }
    reason
}

pub fn reason(input: &Value, fx: &mut Effect<'_>) -> Result<Value, Fault> {
    let forced = !input.is_null();
    if fx("aborted", Value::Null)? == true || fx("kind", Value::Null)? == "aborted" {
        return Ok(json!({ "kind": "aborted" }));
    }
    if fx("kind", Value::Null)? == "error" {
        if forced && fx("invalidCall", Value::Null)? == true {
            fx("clear", Value::Null)?;
            return Ok(budget(input, false));
        }
        return fx("failure", Value::Null);
    }
    if fx("kind", Value::Null)? == "max-tokens" {
        return Ok(json!({ "kind": "max-tokens" }));
    }
    if fx("usageRequired", Value::Null)? == true {
        return Ok(json!({
            "kind": "error", "failure": {
                "message": "provider usage is required by the configured run policy", "code": "USAGE_REQUIRED",
            }
        }));
    }
    if fx("usageUnavailable", Value::Null)? == true {
        return fx("usageStop", Value::Null);
    }
    if forced {
        let answered = fx("hasText", Value::Null)? == true || fx("image", Value::Null)? == true;
        return Ok(budget(input, answered));
    }
    Ok(json!({ "kind": "completed" }))
}
