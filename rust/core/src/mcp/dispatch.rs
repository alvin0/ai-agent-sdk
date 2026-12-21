use super::{JsonField, TextEncoding};
use serde_json::{Value, json};

use super::{lifecycle, options, result, security, server};

pub fn dispatch(operation: &str, input: Value) -> Result<Value, Value> {
    dispatch_with_encoding(operation, input, TextEncoding::Unicode)
}

pub(super) fn dispatch_with_encoding(operation: &str, input: Value, encoding: TextEncoding) -> Result<Value, Value> {
    match operation {
        "cleanupPlan" => Ok(lifecycle::cleanup_plan(&input)),
        "connectAdmission" => lifecycle::connect_admission(&input),
        "serverName" => options::server_name(input.field("name")),
        "reconnectOptions" => options::reconnect(input.field("options")),
        "timeout" => options::timeout(input.field("value"), input.field("field").as_str().unwrap_or_default()),
        "positiveInteger" => options::positive_integer(&input),
        "toolName" => Ok(options::tool_name(&input)),
        "unauthorized" => Ok(lifecycle::unauthorized(&input)),
        "oauthCallback" => lifecycle::oauth_callback(&input),
        "catalogLimit" => lifecycle::catalog_limit(&input),
        "serverRequestFits" => Ok(server::request_fits(&input)),
        "serverHttpFailure" => Ok(server::http_failure(&input)),
        "renderResult" => Ok(result::render(input.get("value"), encoding)),
        "normalizeResult" => Ok(result::normalize(input.field("result"))),
        "remoteToolError" => Ok(result::error_message(&input)),
        "endpoint" => security::endpoint(&input),
        "bodyLimit" => security::body_limit(&input),
        _ => Err(error("Error", format!("Unknown MCP operation: {operation}"))),
    }
}

pub(super) fn error(name: &str, message: impl Into<String>) -> Value {
    json!({ "name": name, "message": message.into() })
}

pub(super) fn close_outcome(input: &Value) -> Value {
    let states = input.field("states").as_array().into_iter().flatten();
    let pending = states.clone().filter(|state| state.as_str() == Some("pending")).count();
    let aborted = input.field("aborted").as_bool() == Some(true);
    let failure = match (pending, aborted) {
        (0, _) if states.clone().any(|state| state.as_str() == Some("failed")) => {
            Some(("MCP_CLOSE_FAILED", "MCP cleanup failed"))
        }
        (0, _) => None,
        (_, true) => Some(("MCP_CLOSE_ABORTED", "MCP cleanup was interrupted before it settled")),
        (_, false) => Some(("MCP_CLOSE_TIMEOUT", "MCP cleanup did not settle before its deadline")),
    };
    let mut report = json!({
        "state": "closed",
        "deadlineReached": !aborted && pending > 0,
        "unsettledOperations": pending,
    });
    if let Some((code, message)) = failure
        && let Some(fields) = report.as_object_mut()
    {
        fields.insert("error".into(), json!({"code": code, "message": message}));
    }
    report
}
