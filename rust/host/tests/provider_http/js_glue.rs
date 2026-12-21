use super::{ResponseFixture, TestResult, required, serve};
use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortSignal, Host, HostError, Value},
        provider_http::run,
    },
};
use serde_json::{Map, json};
use std::{cell::RefCell, io, rc::Rc};
use tokio::net::TcpListener;

type GlueRequest = (String, String, Map<String, Value>, String);

#[tokio::test(flavor = "current_thread")]
async fn replays_javascript_glue_recording_over_tokio_host() -> TestResult {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../../tests/fixtures/parity/js-glue/transport.json"))?;
    let responses: Vec<(u64, String)> = serde_json::from_value(required(&fixture, "responses")?.clone())?;
    let requests: Vec<GlueRequest> = serde_json::from_value(required(&fixture, "requests")?.clone())?;
    let expected: Vec<Value> = serde_json::from_value(required(&fixture, "output")?.clone())?;
    assert_eq!(responses.len(), requests.len());
    assert_eq!(responses.len(), expected.len());
    for ((response, request), expected) in responses.into_iter().zip(requests).zip(expected) {
        replay_glue_response(response, request, expected).await?;
    }

    let echo = TokioHost::new()?
        .with_callback("echo", async |value, _| Ok(value))
        .with_callback("fail", async |_, _| {
            Err(HostError::Callback(json!({
                "code": "fixture", "name": "Thrown", "message": "original value"
            })))
        });
    let signal = AbortSignal::default();
    let echoed = echo.call("echo", json!({"value": 1}), &signal).await?;
    assert_eq!(&echoed, required(&fixture, "echo")?);
    let error = echo.call("fail", Value::Null, &signal).await;
    assert!(matches!(error, Err(HostError::Callback(value)) if value.get("code") == Some(&json!("fixture"))));
    Ok(())
}

async fn replay_glue_response(
    (status, body): (u64, String),
    (url, method, headers, encoded): GlueRequest,
    expected: Value,
) -> TestResult {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = reqwest::Url::parse(&url)?;
    let endpoint = json!({
        "url": format!("http://{}{}", listener.local_addr()?, url.path()),
        "origin": url.origin().ascii_serialization(),
    });
    let response = ResponseFixture {
        status,
        body,
        headers: Map::from_iter([
            ("content-type".into(), json!("application/json")),
            ("retry-after".into(), json!("2")),
        ]),
    };
    let server = tokio::spawn(serve(listener, response, encoded.len()));
    let wire = encoded.clone();
    let decoded = Rc::new(RefCell::new(None));
    let received = Rc::clone(&decoded);
    let host = TokioHost::new()?
        .with_callback("endpoint", async move |_, _| Ok(endpoint.clone()))
        .with_callback("body", async move |_, _| Ok(json!({"encoded": wire})))
        .with_callback("decodeJson", async move |value, _| {
            received.replace(value.get("body").cloned());
            Ok(Value::Null)
        });
    let request = serde_json::from_value(json!({
        "displayName": "Fixture", "provider": "fixture", "model": "fixture", "json": true,
        "headers": headers.iter().collect::<Vec<_>>(), "limits": {}, "maxErrorBodyBytes": 4096,
        "maxRequestBytes": 4096,
    }))?;
    let result = run(&host, request, &AbortSignal::default(), async |_, _| Ok(())).await;
    assert_glue_response(result, decoded.take(), &expected)?;
    let (head, actual) = server.await??;
    assert_eq!(actual, encoded.into_bytes());
    assert_eq!(
        head.lines().next(),
        Some(format!("{method} {} HTTP/1.1", url.path()).as_str())
    );
    for (name, value) in headers {
        let expected = format!("{name}: {}", value.as_str().unwrap_or_default());
        assert!(head.lines().any(|line| line.eq_ignore_ascii_case(&expected)));
    }
    Ok(())
}

fn assert_glue_response(result: Result<Value, Value>, decoded: Option<Value>, expected: &Value) -> TestResult {
    if expected.get("code").is_none() {
        assert_eq!(result, Ok(Value::Null));
        assert_eq!(decoded.as_ref(), Some(expected));
        return Ok(());
    }
    let error = result
        .err()
        .ok_or_else(|| io::Error::other("expected provider HTTP fault"))?;
    assert!(decoded.is_none());
    for field in ["code", "message", "status"] {
        assert_eq!(error.get(field), expected.get(field), "{field}");
    }
    assert_eq!(
        error.get("providerRetryAfterMs").and_then(Value::as_f64),
        expected.get("retryAfter").and_then(Value::as_f64),
    );
    if error.get("syntaxInput").is_some() {
        assert_eq!(error.get("syntaxInput"), Some(&json!("{")));
    }
    Ok(())
}
