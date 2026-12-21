use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};

fn positive(input: Value, name: &str) -> Result<Value, Fault> {
    if input.as_f64().is_some_and(|value| value.fract() == 0.0 && value >= 1.0) {
        return Ok(input);
    }
    Err(Fault::new("RangeError", format!("{name} must be a positive integer")))
}

pub fn settings(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let parallel = positive(host("maxParallel", json!(8))?, "maxParallel")?;
    let bytes = positive(host("maxResultBytes", json!(4 * 1024 * 1024))?, "maxResultBytes")?;
    let duration = if host("hasDuration", Value::Null)? == true {
        let duration = positive(host("maxDurationMs", Value::Null)?, "maxDurationMs")?;
        crate::leaf::dispatch("timeout", &json!({ "value": duration }), host)?;
        duration
    } else {
        Value::Null
    };
    let teardown = positive(host("teardownTimeoutMs", json!(30_000))?, "teardownTimeoutMs")?;
    Ok(json!({
        "maxParallel": parallel, "maxResultBytes": bytes,
        "maxDurationMs": duration, "teardownTimeoutMs": teardown,
    }))
}

pub(crate) const INVALID_CALL_IDENTITY: &str = "tool call identity, name, and raw arguments must be strings";

pub(crate) fn valid_call_identity<E>(mut valid: impl FnMut(&str) -> Result<bool, E>) -> Result<bool, E> {
    Ok(valid("callId")? && valid("toolName")? && valid("rawArguments")?)
}

pub fn call_identity(host: &mut Effect<'_>) -> Result<Value, Fault> {
    if valid_call_identity(|field| host(field, Value::Null).map(|value| value == true))? {
        Ok(Value::Null)
    } else {
        Err(Fault::new("TypeError", INVALID_CALL_IDENTITY))
    }
}

pub fn cancellation(deadline: bool, duration: &Value) -> Value {
    if !deadline {
        return crate::tool::result::failure(&json!("the call was cancelled"), &json!("TOOL_ABORTED"));
    }
    let limit = duration
        .as_f64()
        .map_or_else(|| "configured time limit".to_owned(), |ms| format!("{ms}ms time limit"));
    crate::tool::result::failure(&json!(format!("the tool exceeded its {limit}")), &json!("TOOL_TIMEOUT"))
}

const TOOL_BUDGET_DECLINE: &str = concat!(
    "the turn has spent its tool-call budget. Further work calls will not run either, ",
    "so do not retry it.",
);

fn decline_text(reason: &str) -> String {
    format!(
        concat!(
            "This call was not run: {} Answer now from what you already have, and say plainly ",
            "what is unverified or unfinished.",
        ),
        reason
    )
}

const TOKEN_BUDGET_DECLINE: &str = "the turn has spent its token budget.";

pub(crate) fn token_budget_decline_text() -> String {
    decline_text(TOKEN_BUDGET_DECLINE)
}

pub(crate) fn tool_budget_decline_text() -> String {
    decline_text(TOOL_BUDGET_DECLINE)
}

const USAGE_REQUIRED_DECLINE: &str = concat!(
    "the run policy requires provider usage reporting that the last model call ",
    "did not supply.",
);

pub(crate) fn usage_required_decline_text() -> String {
    decline_text(USAGE_REQUIRED_DECLINE)
}

pub fn decline(reason: &Value) -> Value {
    let text = match reason.as_str() {
        Some("tool-calls") => TOOL_BUDGET_DECLINE,
        Some("repeated-tool-call") => {
            "it repeats a call already made with the same arguments, and repeating it \
            cannot produce a new result. Change approach or finish."
        }
        Some("tool-call-cycle") => {
            "the same sequence of calls has repeated several times without progress. \
            Break the cycle rather than re-entering it."
        }
        Some("tokens") => TOKEN_BUDGET_DECLINE,
        Some("time") => "the turn has spent its time budget.",
        Some("consecutive-tool-errors") => {
            "too many calls in a row have failed. Something in the approach is \
            wrong, not the individual call."
        }
        Some("steps") => "the turn has no model steps left.",
        Some("usage-required") => USAGE_REQUIRED_DECLINE,
        _ => {
            return json!({ "isError": false, "content": [{ "type": "text" }],
                            "meta": { "declined": true, "reason": reason } });
        }
    };
    let text = decline_text(text);
    json!({
        "isError": false, "content": [{ "type": "text", "text": text }],
        "meta": { "declined": true, "reason": reason },
    })
}
