#![cfg(feature = "companion-mcp")]

use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortController, Host, HostError, Value},
        mcp::{agent_limit_failure, agent_result_fields, invoke_server_agent_callback, request_size_fits},
    },
};
use serde_json::json;
use std::{cell::Cell, error::Error, rc::Rc};

#[tokio::test]
async fn advanced_agent_projection_replays_typescript_over_tokio_host() -> Result<(), Box<dyn Error>> {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/mcp/advanced-agent.json"))?;
    for case in cases {
        replay(&case).await?;
    }
    Ok(())
}

async fn replay(case: &Value) -> Result<(), Box<dyn Error>> {
    let expected = case.get("expected").ok_or("missing expected result")?;
    let runtime = case.get("kind").and_then(Value::as_str) == Some("runtime");
    let mode = case.get("mode").and_then(Value::as_str).ok_or("missing mode")?;
    let input = case
        .get("inputLimit")
        .and_then(Value::as_f64)
        .ok_or("missing input limit")?;
    let output = case
        .get("outputLimit")
        .and_then(Value::as_f64)
        .ok_or("missing output limit")?;
    let calls = Rc::new(Cell::new(0));
    let host = agent_host(runtime, mode, &calls)?;
    let signal = AbortController::new().signal();
    let args = json!({"input":"question"});
    let result = if !request_size_fits(bytes(&args)?, input) {
        let (code, message) = agent_limit_failure(true, input);
        tool_error(code, &message)
    } else if mode == "wrong" {
        let session = host.call("open-agent", Value::Null, &signal).await?;
        let invalid = session.get("id").and_then(Value::as_str).ok_or("missing session ID")?;
        tool_error(
            "WRONG_AGENT_SESSION",
            &format!("session factory for 'fixture' returned agent '{invalid}', expected 'original'"),
        )
    } else {
        match invoke_server_agent_callback(&host, &signal).await {
            Ok(reply) => complete(&reply, runtime, output)?,
            Err(error) => {
                host.call("observe-agent-error", error, &signal).await?;
                tool_error("AGENT_FAILED", "agent operation failed")
            }
        }
    };
    assert_eq!(expected.get("calls"), Some(&json!(calls.get())));
    assert_eq!(expected.get("result"), Some(&result));
    Ok(())
}

fn agent_host(runtime: bool, mode: &str, calls: &Rc<Cell<u32>>) -> Result<TokioHost, HostError> {
    let mode = mode.to_owned();
    let counter = Rc::clone(calls);
    Ok(TokioHost::new()?
        .with_callback("open-agent", async |_, _| Ok(json!({"id":"different"})))
        .with_callback("invokeServerAgent", async move |_, _| {
            counter.set(counter.get() + 1);
            match mode.as_str() {
                "throw" => Err(HostError::Callback(json!({"handle":1}))),
                "invalid" => Ok(json!({"text":"résultat"})),
                _ if runtime => Ok(json!({"text":"résultat","runId":"run","traceId":"trace"})),
                _ => Ok(json!({"text":"résultat","outcome":{"kind":"complete"},"conversationId":"conversation"})),
            }
        })
        .with_callback("observe-agent-error", async |error, _| {
            assert_eq!(error, json!({"handle":1}));
            Ok(Value::Null)
        }))
}

fn complete(value: &Value, runtime: bool, limit: f64) -> Result<Value, Box<dyn Error>> {
    if !runtime && value.get("outcome").is_none() {
        return Ok(tool_error(
            "INVALID_AGENT_RESULT",
            "agent outcome was not lossless JSON",
        ));
    }
    let text = value.get("text").ok_or("missing text")?;
    let mut structured = serde_json::Map::new();
    structured.insert("text".into(), text.clone());
    for &field in agent_result_fields(!runtime) {
        structured.insert(
            field.into(),
            value.get(field).ok_or("missing structured field")?.clone(),
        );
    }
    let result = json!({"content":[{"type":"text","text":text}],"structuredContent":structured});
    if !request_size_fits(bytes(&result)?, limit) {
        let (code, message) = agent_limit_failure(false, limit);
        return Ok(tool_error(code, &message));
    }
    Ok(result)
}

fn tool_error(code: &str, message: &str) -> Value {
    json!({"isError":true,"content":[{"type":"text","text":format!("Error: {message}")}],
        "structuredContent":{"error":{"message":message,"code":code}}})
}

fn bytes(value: &Value) -> Result<f64, Box<dyn Error>> {
    Ok(f64::from(u32::try_from(serde_json::to_string(value)?.len())?))
}
