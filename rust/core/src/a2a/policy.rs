use serde_json::{Value, json};

use super::messages::{field, text};

pub(super) fn redirect(input: &Value) -> Value {
    if field(input, "followed") == true {
        return json!({"error": "A2A HTTP transport rejected an already-followed redirect"});
    }
    let status = field(input, "status").as_u64();
    if !matches!(status, Some(301 | 302 | 303 | 307 | 308)) {
        return Value::Null;
    }
    if field(input, "allowed") == false {
        return json!({"error": "A2A HTTP transport rejected a redirect"});
    }
    if field(input, "hop").as_u64().is_some_and(|hop| hop >= 5) {
        return json!({"error": "A2A HTTP transport exceeded the 5-redirect limit"});
    }
    if field(input, "location").is_null() {
        return json!({"error": "A2A HTTP transport received a redirect without a location"});
    }
    json!({"location": field(input, "location")})
}

pub(super) fn redirect_method(input: &Value) -> Value {
    let status = field(input, "status").as_u64();
    let get = status == Some(303) || matches!(status, Some(301 | 302)) && field(input, "method") == "POST";
    if !get && field(input, "streaming") == true {
        return json!({"error": "A2A HTTP transport cannot replay a streaming request across a redirect"});
    }
    json!({"get": get})
}

pub(super) fn key(value: &Value, label: &str, byte_limit: bool) -> Result<Value, String> {
    let value = value
        .as_str()
        .filter(|text| !text.trim_matches(crate::code_mode::js_space).is_empty());
    let Some(value) = value else {
        return Err(format!("{label} must be a non-empty string"));
    };
    let (units, bytes) = super::super::js_json_utf16::text_size(value);
    if byte_limit && bytes > 1024 {
        return Err(format!("{label} must not exceed 1024 bytes"));
    }
    if !byte_limit && units > 256 {
        return Err(format!("{label} must be at most 256 characters"));
    }
    Ok(json!(value))
}

pub(super) fn task_admission(input: &Value) -> Value {
    let (code, message) = if field(input, "disposed") == true {
        ("A2A_EXECUTOR_DISPOSED", "A2A executor is disposed".into())
    } else if field(input, "duplicate") == true {
        let id = text(input, "taskId");
        ("A2A_TASK_DUPLICATE", format!("A2A task '{id}' is already running"))
    } else if at_capacity(field(input, "count"), field(input, "limit")) {
        let limit = field(input, "limit");
        (
            "A2A_TASK_LIMIT",
            format!("A2A executor reached its {limit}-running-task limit"),
        )
    } else {
        return Value::Null;
    };
    json!({"code": code, "message": message})
}

pub(super) fn at_capacity(count: &Value, limit: &Value) -> bool {
    count
        .as_u64()
        .zip(limit.as_u64())
        .is_some_and(|(count, limit)| count >= limit)
}

pub(super) fn expired(now: &Value, touched: &Value, ttl: &Value) -> bool {
    let age = now.as_f64().unwrap_or_default() - touched.as_f64().unwrap_or_default();
    super::capacity::expired(false, age, ttl.as_f64().unwrap_or_default())
}
