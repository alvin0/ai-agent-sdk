//! Validate the JSON-RPC envelope before considering MCP method parameters.
use super::{Id, LEGACY, McpRequest, Method, Outcome};
use serde::Serialize;
use serde_json::Value;

pub(super) const SUPPORTED: [&str; 5] = [LEGACY, "2025-06-18", "2025-03-26", "2024-11-05", "2024-10-07"];

pub(super) struct Invalid;

fn valid_id(id: &Value) -> bool {
    id.is_string() || id.as_i64().is_some_and(|v| v.unsigned_abs() <= 9_007_199_254_740_991)
}
fn response(body: &Value) -> bool {
    let valid_error = body.get("error").is_some_and(|err| {
        err.get("code").is_some_and(Value::is_i64) && err.get("message").is_some_and(Value::is_string)
    });
    valid_error || body.get("result").is_some_and(Value::is_object)
}

pub(super) fn parse(body: Value) -> Result<Option<McpRequest>, Invalid> {
    if body.get("jsonrpc").and_then(Value::as_str) != Some("2.0") || body.get("id").is_some_and(|id| !valid_id(id)) {
        return Err(Invalid);
    }
    if body.get("id").is_some() && response(&body) {
        return Ok(None);
    }
    let Some(name) = body.get("method").and_then(Value::as_str) else {
        return Err(Invalid);
    };
    if body.get("params").is_some_and(|v| !v.is_object()) {
        return Err(Invalid);
    }
    let id: Option<Id> = body.get("id").and_then(|v| serde_json::from_value(v.clone()).ok());
    let method = match invalid_params(name, body.get("params")) {
        Some(outcome) => Method::Invalid(outcome),
        None => serde_json::from_value(body).unwrap_or(Method::Unknown),
    };
    Ok(Some(McpRequest {
        jsonrpc: "2.0".into(),
        id,
        method,
    }))
}

#[derive(Serialize)]
struct Issue<'a> {
    expected: &'a str,
    code: &'static str,
    path: Vec<&'a str>,
    message: String,
}

fn received(value: Option<&Value>) -> &'static str {
    match value {
        None => "undefined",
        Some(Value::Null) => "null",
        Some(Value::Number(_)) => "number",
        Some(Value::String(_)) => "string",
        Some(Value::Array(_)) => "array",
        Some(Value::Bool(_)) => "boolean",
        Some(Value::Object(_)) => "object",
    }
}

fn issue<'a>(field: Option<&'a str>, expected: &'a str, value: Option<&Value>) -> Issue<'a> {
    let actual = received(value);
    Issue {
        expected,
        code: "invalid_type",
        path: std::iter::once("params").chain(field).collect(),
        message: format!("Invalid input: expected {expected}, received {actual}"),
    }
}

fn invalid_params(name: &str, params: Option<&Value>) -> Option<Outcome> {
    let mut issues = Vec::new();
    match (name, params) {
        ("initialize" | "tools/call", None) => issues.push(issue(None, "object", None)),
        ("tools/call", Some(params)) => {
            let name = params.get("name");
            if !name.is_some_and(Value::is_string) {
                issues.push(issue(Some("name"), "string", name));
            }
            if let Some(input) = params.get("arguments")
                && !input.is_object()
            {
                issues.push(issue(Some("arguments"), "record", Some(input)));
            }
        }
        _ => return None,
    }
    if issues.is_empty() {
        return None;
    }
    let detail = serde_json::to_string_pretty(&issues).ok()?;
    Some(if name == "tools/call" {
        Outcome::Error {
            code: -32602,
            message: format!("Invalid tools/call request: {detail}"),
        }
    } else {
        Outcome::Error {
            code: -32603,
            message: detail,
        }
    })
}
