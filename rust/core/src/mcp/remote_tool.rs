use serde_json::{Value, json};

use crate::io::{AbortSignal, Host};

use super::{JsonField, dispatch::error, effects::call, result};

pub async fn invoke(host: &impl Host, input: &Value, signal: &AbortSignal) -> Result<Value, Value> {
    let reply = call(host, "callRemoteTool", Value::Null, signal).await?;
    let limit = input.field("maxBytes").as_u64().unwrap_or_default();
    let server = input.field("serverName").as_str().unwrap_or_default();
    let tool = input.field("toolName").as_str().unwrap_or_default();
    check(server, tool, reply.field("bytes").as_u64().unwrap_or_default(), limit)?;
    let raw = call(host, "readRemoteToolResult", Value::Null, signal).await?;
    if raw.field("isError").as_bool() == Some(true) {
        return Ok(json!({"remoteError": true}));
    }
    Ok(json!({"result": result::normalize(raw.field("result"))}))
}

pub(super) fn check(server: &str, tool: &str, bytes: u64, limit: u64) -> Result<(), Value> {
    if bytes > limit {
        return Err(error(
            "RangeError",
            format!("MCP tool '{server}/{tool}' result exceeds the {limit}-byte limit"),
        ));
    }
    Ok(())
}
