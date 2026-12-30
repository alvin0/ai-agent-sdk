use serde_json::{Value, json};

use super::{JsonField, dispatch::error};

const MAX_TIMEOUT: f64 = 2_147_483_647.0;
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

pub(super) fn server_name(name: &Value) -> Result<Value, Value> {
    let valid = name.as_str().is_some_and(|name| {
        let mut bytes = name.bytes();
        name.len() <= 64
            && bytes.next().is_some_and(|byte| byte.is_ascii_alphabetic())
            && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    });
    if valid {
        Ok(Value::Null)
    } else {
        Err(error(
            "TypeError",
            "MCP serverName must match /^[A-Za-z][A-Za-z0-9_-]{0,63}$/",
        ))
    }
}

fn integer(value: &Value, max: f64) -> bool {
    value
        .as_f64()
        .is_some_and(|value| value.fract() == 0.0 && (1.0..=max).contains(&value))
}

pub(super) fn timeout(value: &Value, field: &str) -> Result<Value, Value> {
    if integer(value, MAX_TIMEOUT) {
        Ok(value.clone())
    } else {
        Err(error(
            "RangeError",
            format!("{field} must be an integer between 1 and 2147483647 milliseconds"),
        ))
    }
}

pub(super) fn positive_integer(input: &Value) -> Result<Value, Value> {
    let value = input.field("value");
    if integer(value, MAX_SAFE_INTEGER) {
        Ok(value.clone())
    } else {
        let field = input.field("field").as_str().unwrap_or_default();
        Err(error("TypeError", format!("{field} must be a positive safe integer")))
    }
}

pub(super) fn reconnect(input: &Value) -> Result<Value, Value> {
    let get = |field, default| {
        let value = input.field(field);
        if value.is_null() { default } else { value.clone() }
    };
    let initial = timeout(&get("initialDelayMs", json!(500)), "reconnect.initialDelayMs")?;
    let maximum = timeout(&get("maxDelayMs", json!(30_000)), "reconnect.maxDelayMs")?;
    if initial.as_f64() > maximum.as_f64() {
        return Err(error(
            "TypeError",
            "reconnect.initialDelayMs must be less than or equal to reconnect.maxDelayMs",
        ));
    }
    let attempts = get("maxAttempts", json!(10));
    if !integer(&attempts, f64::MAX) {
        return Err(error("TypeError", "reconnect.maxAttempts must be a positive integer"));
    }
    Ok(json!({
        "enabled": if input == false { json!(false) } else { get("enabled", json!(true)) },
        "initialDelayMs": initial,
        "maxDelayMs": maximum,
        "maxAttempts": attempts,
    }))
}

pub(super) fn tool_name(input: &Value) -> Value {
    let remote = input.field("remoteName").as_str().unwrap_or_default();
    let server = input.field("serverName").as_str().unwrap_or_default();
    json!(public_name(server, remote, input.field("prefixed") == true))
}

pub(crate) fn public_name(server: &str, remote: &str, prefixed: bool) -> String {
    if prefixed {
        format!("mcp__{server}__{remote}")
    } else {
        remote.to_owned()
    }
}
