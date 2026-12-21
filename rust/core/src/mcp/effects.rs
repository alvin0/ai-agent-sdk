use super::{JsonField, TextEncoding};
use serde_json::{Value, json};

use crate::io::{
    AbortSignal, Host, HostError,
    bridge::{BridgeTask, SyncEffects},
};

use super::{dispatch::error, security};

pub fn task(operation: &str, input: &str, sync: SyncEffects) -> serde_json::Result<BridgeTask> {
    let input = serde_json::from_str(&crate::js_json_utf16::encode(input))?;
    let operation = operation.to_owned();
    Ok(BridgeTask::new(sync, |host, signal| async move {
        let outcome = match operation.as_str() {
            "deadline" => super::deadline::run(&host, &input, &signal).await,
            "finishOAuth" => super::lifecycle::finish_oauth(&host, &signal).await,
            "connect" => super::startup::connect(&host, &input, &signal).await,
            "remoteTool" => super::remote_tool::invoke(&host, &input, &signal).await,
            "serverAgentCallback" => invoke_server_agent_callback(&host, &signal).await,
            "serverTool" => super::server::tool_with_encoding(&host, &input, &signal, TextEncoding::JavaScript).await,
            "close" => super::close::close(&host, &input, &signal).await,
            "guardedFetch" => guarded_fetch(&host, input, &signal).await,
            _ => Err(error("Error", format!("Unknown MCP task: {operation}"))),
        };
        outcome.map_err(|fault| {
            if fault.get("handle").is_some() {
                fault
            } else {
                json!({"mcpFault": fault})
            }
        })
    })
    .with_js_utf16(false))
}

/// Invoke an agent callback. Bindings can retain the original result in the
/// host and acknowledge it with a null reply when the task only needs settlement.
pub async fn invoke_server_agent_callback(host: &impl Host, signal: &AbortSignal) -> Result<Value, Value> {
    call(host, "invokeServerAgent", Value::Null, signal).await
}

/// The host supplies WHATWG URL facts and owns each fetch response and RequestInit.
pub async fn guarded_fetch(host: &impl Host, input: Value, signal: &AbortSignal) -> Result<Value, Value> {
    let options = input.field("options");
    let mut endpoint = call(host, "resolve", json!({"url": input.field("url")}), signal).await?;
    authorize(host, &endpoint, options, signal).await?;
    let mut hop = 0;
    let mut update = Value::Null;
    loop {
        let head = call(
            host,
            "fetch",
            json!({"url": endpoint.field("href"), "update": update}),
            signal,
        )
        .await?;
        let redirect = security::redirect(&json!({
            "opaque": head.field("opaque"), "status": head.field("status"), "location": head.field("location"),
            "allowed": options.field("allowRedirects"), "hop": hop, "maxHops": input.field("maxHops"),
            "method": head.field("method"),
        }));
        if matches!(redirect, Ok(Value::Null)) {
            let mut response = json!({
                "requestOrigin": endpoint.field("origin"), "options": options,
                "bytes": head.field("bytes"), "limit": options.field("maxTransportBytes"),
            });
            if let Some(endpoint) = head.get("endpoint")
                && let Some(fields) = response.as_object_mut()
            {
                fields.insert("endpoint".into(), endpoint.clone());
            }
            if let Err(failure) = security::response(&response) {
                call(host, "cancel", Value::Null, signal).await?;
                return Err(failure);
            }
            return Ok(Value::Null);
        }
        call(host, "cancel", Value::Null, signal).await?;
        let redirect = redirect?;
        let next = call(
            host,
            "resolve",
            json!({"url":head.field("location"), "base":endpoint.field("href")}),
            signal,
        )
        .await?;
        authorize(host, &next, options, signal).await?;
        if redirect.field("switchToGet").as_bool() != Some(true) && head.field("streaming").as_bool() == Some(true) {
            return Err(error(
                "Error",
                "MCP HTTP transport cannot replay a streaming body across a redirect",
            ));
        }
        update = json!({
            "switchToGet": redirect.field("switchToGet"),
            "crossesOrigin": endpoint.field("origin") != next.field("origin"),
        });
        endpoint = next;
        hop += 1;
    }
}

async fn authorize(host: &impl Host, endpoint: &Value, options: &Value, signal: &AbortSignal) -> Result<(), Value> {
    security::endpoint(&json!({"endpoint": endpoint, "options": options}))?;
    if options.field("validate").as_bool() == Some(true) {
        call(host, "validate", endpoint.field("href").clone(), signal).await?;
    }
    Ok(())
}

pub(super) async fn call(host: &impl Host, name: &str, payload: Value, signal: &AbortSignal) -> Result<Value, Value> {
    host.call(name, payload, signal).await.map_err(|failure| match failure {
        HostError::Callback(cause) | HostError::Aborted(cause) | HostError::Network(cause) => cause,
        other => error("Error", other.to_string()),
    })
}
