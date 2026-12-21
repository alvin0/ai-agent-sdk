use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortController, HostError, bridge::sync_policy::Fault},
        node::{self, hooks::command},
        observability::companion,
    },
};
use serde_json::{Value, json};

#[tokio::test]
async fn replays_command_hook_capture_and_outcome() -> Result<(), Box<dyn std::error::Error>> {
    let rows: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/hooks-node/n4-command.json"
    ))?;
    for row in rows {
        let name = row
            .get("name")
            .and_then(Value::as_str)
            .ok_or("missing case name")?
            .to_owned();
        let deadline = if name == "deadline" { 50 } else { 1500 };
        let limit = if matches!(name.as_str(), "overflow" | "blocked with truncated UTF-8") {
            3
        } else {
            100
        };
        let controller = AbortController::new();
        if name == "aborted" {
            controller.abort(json!({"source": "fixture"}));
        }
        let event = if name == "blocked with truncated UTF-8" {
            "PreToolUse"
        } else {
            "SessionStart"
        };
        let host = TokioHost::new()?.with_callback("hooks.command", async move |payload, _| {
            assert_eq!(payload.get("timeoutMs"), Some(&json!(deadline)));
            assert_eq!(payload.get("maxOutputBytes"), Some(&json!(limit)));
            command_exit(&name)
        });
        let options = json!({
            "options": {"command": "fixture", "timeoutMs": deadline, "maxOutputBytes": limit},
            "cwd": "/project", "fields": {"hookEventName": event}
        });
        let output = command::command(&host, &options, &controller.signal()).await?;
        let public = if let Some(message) = output.get("hookError") {
            json!({"error": {"name": "HookHandlerError", "message": message}})
        } else {
            json!({"value": output.get("value")})
        };
        assert_eq!(Some(&public), row.get("outcome"));
    }
    Ok(())
}

fn command_exit(name: &str) -> Result<Value, HostError> {
    Ok(match name {
        "plain" => json!({"code": 0, "stdout": "command context", "stderr": ""}),
        "ignored stdin" => json!({"code": 0, "stdout": "ready", "stderr": ""}),
        "failed exit" => json!({"code": 1, "stdout": "", "stderr": "reason"}),
        "overflow" => json!({"code": 0, "stdout": "too", "stdoutOverflow": true}),
        "blocked with truncated UTF-8" => {
            let stderr = command::decode_capture(b"no\xc3", true);
            json!({"code": 2, "stdout": "", "stderr": stderr, "stderrOverflow": true})
        }
        "deadline" => return Err(HostError::Timeout),
        _ => return Err(HostError::Other(format!("unexpected process effect for {name}"))),
    })
}

#[test]
fn replays_otel_status_diagnostics_and_trace_headers() -> Result<(), Box<dyn std::error::Error>> {
    let recording: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/observation/n4-otel-lifecycle.json"
    ))?;
    let policy = |operation, input: &Value| {
        companion::dispatch(operation, input, &mut |_, _| {
            Err(Fault::invalid("unexpected OpenTelemetry effect"))
        })
    };
    let calls = recording
        .get("calls")
        .and_then(Value::as_array)
        .ok_or("missing call trace")?;
    for call in calls
        .iter()
        .filter(|call| call.get(0).is_some_and(|value| value == "status"))
    {
        let status = call.get(2).ok_or("missing published status")?;
        let operation = status.get("message").cloned().unwrap_or(json!("success"));
        assert_eq!(Some(&policy("otel.completionCode", &operation)?), status.get("code"));
    }
    for diagnostic in recording
        .get("diagnostics")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let code = diagnostic.get("code").unwrap_or(&Value::Null);
        assert_eq!(
            Some(&policy("otel.diagnosticMessage", code)?),
            diagnostic.get("message")
        );
    }
    let mut headers = Vec::new();
    for context in recording
        .get("correlations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        headers.push(policy(
            "otel.traceparent",
            &json!({
                "traceId": context.get("traceId"), "spanId": context.get("spanId"), "traceFlags": 0
            }),
        )?);
    }
    assert_eq!(Some(&json!(headers)), recording.get("traceparents"));
    Ok(())
}

#[test]
fn replays_observed_mcp_transport_retention() -> Result<(), Box<dyn std::error::Error>> {
    let recording: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/mcp-node-server/n4-observed.json"
    ))?;
    let mut keys = json!([]);
    for entry in recording.get("calls").and_then(Value::as_array).into_iter().flatten() {
        let step = match entry.get(0).and_then(Value::as_str) {
            Some("received") => "receive",
            Some("send") => "finish",
            Some("closed") => "abort",
            _ => continue,
        };
        let key = node::policy(
            "mcpServer.messageKey",
            &json!({
                "id": entry.pointer("/1/id"), "hasField": step != "abort"
            }),
            &mut |_, _| Ok(Value::Null),
        )
        .map_err(policy_error)?;
        let result = node::policy(
            "mcpServer.step",
            &json!({
                "operation": step, "pending": keys, "key": key, "status": "success"
            }),
            &mut |_, _| Ok(Value::Null),
        )
        .map_err(policy_error)?;
        keys = result.get("pending").cloned().ok_or("missing transport keys")?;
        if step == "receive" {
            assert_eq!(entry.get(2), keys.as_array().map(|keys| json!(keys.len())).as_ref());
        }
    }
    assert_eq!(
        recording.get("active"),
        keys.as_array().map(|keys| json!(keys.len())).as_ref()
    );
    Ok(())
}

fn policy_error(error: Value) -> std::io::Error {
    std::io::Error::other(error.get("message").and_then(Value::as_str).unwrap_or_default())
}

#[cfg(feature = "companion-a2a")]
#[tokio::test]
async fn replays_rpc_transport_request_and_sse_batch() -> Result<(), Box<dyn std::error::Error>> {
    use ai_agent_sdk::core::a2a;

    let recording: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/a2a/n4-rpc-transport.json"))?;
    let requests = recording
        .get("requests")
        .and_then(Value::as_array)
        .ok_or("missing requests")?;
    for (expected_id, request) in (1..).zip(requests) {
        let body: Value = serde_json::from_str(request.get("body").and_then(Value::as_str).ok_or("missing request")?)?;
        let generated = a2a::call(
            "rpcRequest",
            &json!([body.get("method"), body.get("params"), expected_id])
                .as_array()
                .cloned()
                .ok_or("missing request facts")?,
        )?;
        assert_eq!(body, generated);
    }
    let frames = recording.get("frames").cloned().ok_or("missing frames")?;
    let host = TokioHost::new()?.with_callback("readSse", async move |_, _| Ok(frames.clone()));
    use ai_agent_sdk::core::io::{AbortSignal, Host};
    let frames = host.call("readSse", Value::Null, &AbortSignal::default()).await?;
    let mut parser = a2a::Sse::default();
    for frame in frames.as_array().into_iter().flatten().filter_map(Value::as_str) {
        let parsed = parser.push(frame, false);
        let event = parsed.pointer("/events/0").ok_or("missing event")?;
        let payload = a2a::call(
            "rpcDecode",
            &[event.clone(), json!(1), json!("SendStreamingMessage"), json!(true)],
        )?;
        assert_eq!(
            payload.pointer("/result/message/messageId"),
            recording.pointer("/values/0/payload/value/messageId")
        );
    }
    Ok(())
}
