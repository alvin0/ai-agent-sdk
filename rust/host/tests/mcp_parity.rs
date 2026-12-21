#![cfg(feature = "companion-mcp")]

use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortController, HostError, Value},
        mcp::{close_with_host, connect_with_host, execute_server_tool, guarded_fetch},
    },
};
use reqwest::Url;
use serde_json::json;
use std::{cell::RefCell, io, rc::Rc};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

#[derive(Default)]
struct Observations {
    visited: Vec<Value>,
    cancelled: Vec<usize>,
    method: String,
    header: Option<&'static str>,
}

fn fixture_host(path: Vec<Value>, observations: &Rc<RefCell<Observations>>) -> Result<TokioHost, HostError> {
    let fetched = Rc::clone(observations);
    let cancelled = Rc::clone(observations);
    Ok(TokioHost::new()?
        .with_callback("resolve", async |request, _| {
            let href = text(&request, "url");
            let parsed = match request.get("base").and_then(Value::as_str) {
                Some(base) => Url::parse(base).and_then(|base| base.join(href)),
                None => Url::parse(href),
            };
            let url = parsed.map_err(|error| HostError::Other(error.to_string()))?;
            let hostname = url.host_str().unwrap_or_default();
            let protocol = format!("{}:", url.scheme());
            Ok(json!({
                "href": url.as_str(), "hostname": hostname, "protocol": protocol,
                "origin": url.origin().ascii_serialization(),
                "hasCredentials": !url.username().is_empty() || url.password().is_some(),
            }))
        })
        .with_callback("fetch", async move |request, _| {
            let mut observed = fetched.borrow_mut();
            let update = request.get("update").unwrap_or(&Value::Null);
            if update.get("crossesOrigin").and_then(Value::as_bool) == Some(true) {
                observed.header = None;
            }
            if update.get("switchToGet").and_then(Value::as_bool) == Some(true) {
                observed.method = "GET".into();
            }
            let step = path
                .get(observed.visited.len())
                .ok_or_else(|| HostError::Other("unexpected fetch".into()))?;
            let visit = json!({
                "url": request.get("url"), "method": observed.method, "header": observed.header,
            });
            observed.visited.push(visit);
            Ok(json!({
                "status": step.get("status"), "location": step.get("location"),
                "bytes": step.get("bytes"), "method": observed.method,
            }))
        })
        .with_callback("cancel", async move |_, _| {
            let mut observed = cancelled.borrow_mut();
            let last = observed.visited.len().saturating_sub(1);
            observed.cancelled.push(last);
            Ok(Value::Null)
        }))
}

#[tokio::test(flavor = "current_thread")]
async fn replays_typescript_guarded_fetch_through_tokio_host() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/mcp/http.json"))?;
    let cases = fixture
        .get("cases")
        .and_then(Value::as_array)
        .ok_or_else(|| io::Error::other("missing cases"))?;
    for case in cases {
        let observations = Rc::new(RefCell::new(Observations {
            method: text(case, "method").to_owned(),
            header: Some("fixture"),
            ..Observations::default()
        }));
        let path = case
            .get("path")
            .and_then(Value::as_array)
            .ok_or_else(|| io::Error::other("missing path"))?;
        let host = fixture_host(path.clone(), &observations)?;
        let result = guarded_fetch(
            &host,
            json!({"url": fixture.get("base"), "options": fixture.get("options"), "maxHops": 5}),
            &AbortController::new().signal(),
        )
        .await;
        let mut observed = observations.borrow_mut();
        let outcome = match result {
            Ok(_) => {
                let last = observed.visited.len().saturating_sub(1);
                observed.cancelled.push(last);
                json!({"status": path.get(last).and_then(|step| step.get("status"))})
            }
            Err(fault) => fault,
        };
        let actual = json!({"outcome": outcome, "visited": observed.visited, "cancelled": observed.cancelled});
        assert_eq!(Some(&actual), case.get("expected"));
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn replays_close_reports_through_tokio_host() -> TestResult {
    let cases: Vec<Value> = serde_json::from_str(include_str!("../../../tests/fixtures/parity/mcp/close.json"))?;
    for case in cases {
        let states = case
            .get("states")
            .and_then(Value::as_array)
            .ok_or_else(|| io::Error::other("missing states"))?;
        let pending = states.iter().any(|state| state.as_str() == Some("pending"));
        let states = Value::Array(states.clone());
        let host = TokioHost::new()?
            .with_callback("startCleanup", async |_, _| Ok(Value::Null))
            .with_callback("waitCleanup", async move |_, _| pending_cleanup(pending).await)
            .with_callback("cleanupStates", async move |_, _| Ok(states.clone()));
        let abort = AbortController::new();
        if case.get("aborted").and_then(Value::as_bool) == Some(true) {
            abort.abort("fixture abort");
        }
        let report = close_with_host(&host, &json!({"timeoutMs": 10}), &abort.signal())
            .await
            .map_err(|error| io::Error::other(error.to_string()))?;
        for field in ["state", "deadlineReached", "unsettledOperations"] {
            assert_eq!(report.get(field), case.pointer(&format!("/expected/{field}")));
        }
        for field in ["code", "message"] {
            assert_eq!(
                report.pointer(&format!("/error/{field}")),
                case.pointer(&format!("/expected/error/{field}"))
            );
        }
    }
    Ok(())
}

async fn pending_cleanup(pending: bool) -> Result<Value, HostError> {
    if pending {
        std::future::pending::<()>().await;
    }
    Ok(Value::Null)
}

#[tokio::test(flavor = "current_thread")]
async fn replays_server_tool_results_through_tokio_host() -> TestResult {
    let cases: Vec<Value> = serde_json::from_str(include_str!("../../../tests/fixtures/parity/mcp/server-tool.json"))?;
    for case in cases {
        let callback = case.get("callback").cloned().unwrap_or_default();
        let host = TokioHost::new()?.with_callback("executeTool", async move |_, _| Ok(callback.clone()));
        let input = case
            .get("input")
            .ok_or_else(|| io::Error::other("missing tool input"))?;
        let result = execute_server_tool(&host, input, &AbortController::new().signal())
            .await
            .map_err(|error| io::Error::other(error.to_string()))?;
        assert_eq!(result.get("result"), case.get("expected"));
    }
    Ok(())
}

fn connect_host(mode: String, trace: &Rc<RefCell<Vec<Value>>>) -> Result<TokioHost, HostError> {
    let opened = Rc::clone(trace);
    let closed = Rc::clone(trace);
    let unauthorized = Rc::clone(trace);
    let failed = Rc::clone(trace);
    let aborting = mode == "abort";
    Ok(TokioHost::new()?
        .with_callback("connectCandidate", async move |candidate, _| {
            let mut trace = opened.borrow_mut();
            let fallback = candidate.as_u64() == Some(1);
            trace.push(json!(if fallback { "fallback" } else { "primary" }));
            let outcome = match (mode.as_str(), fallback) {
                ("success", _) | ("fallback", true) => {
                    trace.extend([json!("connected"), json!("ready"), json!(fallback)]);
                    "ready"
                }
                ("unauthorized", _) => "unauthorized",
                ("abort", _) => "failed",
                _ => "retryable",
            };
            Ok(json!(outcome))
        })
        .with_callback("closeCandidate", async move |_, _| {
            closed.borrow_mut().push(json!("close"));
            Ok(Value::Null)
        })
        .with_callback("authorizeCandidate", async move |_, _| {
            unauthorized
                .borrow_mut()
                .extend([json!("close"), json!("authentication-failed")]);
            Err(HostError::Callback(json!("fixture unauthorized")))
        })
        .with_callback("failConnect", async move |_, _| {
            failed.borrow_mut().push(json!("reconnect"));
            let message = if aborting {
                "fixture stopped"
            } else {
                "fixture unavailable"
            };
            Err(HostError::Callback(json!(message)))
        }))
}

#[tokio::test(flavor = "current_thread")]
async fn replays_connection_startup_through_tokio_host() -> TestResult {
    let cases: Vec<Value> = serde_json::from_str(include_str!("../../../tests/fixtures/parity/mcp/startup.json"))?;
    for case in cases {
        let mode = text(&case, "mode");
        let trace = Rc::new(RefCell::new(vec![json!("connecting")]));
        let host = connect_host(mode.into(), &trace)?;
        let candidates = if matches!(mode, "abort" | "fallback") { 2 } else { 1 };
        let result = connect_with_host(
            &host,
            &json!({"candidates": candidates}),
            &AbortController::new().signal(),
        )
        .await;
        if let Err(failure) = result {
            trace.borrow_mut().push(failure);
        }
        assert_eq!(Some(&Value::Array(trace.take())), case.get("expected"), "{mode}");
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn replays_remote_tool_outcomes_through_tokio_host() -> TestResult {
    let cases: Vec<Value> = serde_json::from_str(include_str!("../../../tests/fixtures/parity/mcp/remote-tool.json"))?;
    for case in cases {
        let bytes = case.get("bytes").cloned().unwrap_or_default();
        let result = case.get("result").cloned().unwrap_or_default();
        let error = result.get("isError").and_then(Value::as_bool) == Some(true);
        let host = TokioHost::new()?
            .with_callback("callRemoteTool", async move |_, _| Ok(json!({"bytes": bytes})))
            .with_callback("readRemoteToolResult", async move |_, _| {
                Ok(json!({"isError": error, "result": result}))
            });
        let outcome = ai_agent_sdk::core::mcp::invoke_remote_tool(
            &host,
            &json!({"maxBytes": case.get("maxBytes"), "serverName": "fixture", "toolName": "run"}),
            &AbortController::new().signal(),
        )
        .await;
        if error {
            assert_eq!(outcome, Ok(json!({"remoteError": true})));
            let message = ai_agent_sdk::core::mcp::dispatch(
                "remoteToolError",
                json!({"serverName": "fixture", "toolName": "run", "result": case.get("result")}),
            );
            assert_eq!(message.as_ref().ok(), case.pointer("/expected/error/message"));
        } else {
            let actual = outcome.unwrap_or_else(|fault| json!({"error": fault}));
            assert_eq!(Some(&actual), case.get("expected"));
        }
    }
    Ok(())
}
