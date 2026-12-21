use super::{TestResult, field, policy, serve_request};
use ai_agent_sdk::{
    TokioHost,
    core::{io::AbortSignal, provider_copilot},
};
use serde_json::{Value, json};
use std::{io, time::Duration};
use tokio::net::TcpListener;

#[tokio::test(flavor = "current_thread")]
async fn copilot_http_glue_matches_typescript_recording() -> TestResult {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../../tests/fixtures/parity/copilot/http-glue.json"))?;
    let expected_pin = field(&fixture, "pin");
    let pin = policy(
        "issuer",
        &json!({ "field": "baseUrl", "url": {
            "href": "https://example.test/service///", "origin": "https://example.test", "protocol": "https:"
        }}),
    )?;
    assert_eq!(&pin, expected_pin);
    let path = policy(
        "path",
        &json!({ "field": "baseUrl", "href": field(&pin, "href"), "path": "/chat/completions" }),
    )?;
    assert_eq!(&path, field(&fixture, "path"));
    assert_http_glue_faults(&fixture)?;

    let host = TokioHost::new()?;
    let signal = AbortSignal::default();
    assert_http_glue_wire(&host, &signal, &fixture, false).await?;
    assert_http_glue_wire(&host, &signal, &fixture, true).await?;
    Ok(())
}

fn assert_http_glue_faults(fixture: &Value) -> TestResult {
    for (name, input, expected) in [
        (
            "path",
            json!({ "field": "baseUrl", "href": "https://example.test/service", "path": "//external.test/" }),
            "invalidPath",
        ),
        (
            "issuer",
            json!({ "field": "baseUrl", "url": {
                "href": "http://example.test/", "origin": "http://example.test", "protocol": "http:"
            }}),
            "invalidIssuer",
        ),
        (
            "positiveInteger",
            json!({ "field": "maxResponseBytes", "value": "NaN" }),
            "invalidLimit",
        ),
    ] {
        let Err(fault) = provider_copilot::policy(&format!("copilot:{name}"), &input) else {
            return Err(io::Error::other(format!("expected {name} to fail")).into());
        };
        let fault = serde_json::to_value(fault)?;
        let recorded = field(fixture, expected);
        assert_eq!(field(&fault, "type"), field(recorded, "name"));
        assert_eq!(field(&fault, "code"), field(recorded, "code"));
        assert_eq!(field(&fault, "message"), field(recorded, "message"));
    }
    Ok(())
}

async fn assert_http_glue_wire(host: &TokioHost, signal: &AbortSignal, fixture: &Value, oversized: bool) -> TestResult {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let recorded = field(fixture, "request");
    let recorded_url = field(recorded, "url").as_str().unwrap_or_default();
    let path = recorded_url
        .strip_prefix("https://example.test")
        .ok_or_else(|| io::Error::other("fixture URL must use the recorded origin"))?;
    let url = format!("http://{}{path}", listener.local_addr()?);
    let body = field(recorded, "body");
    let request = json!({
        "mode": "read", "request": { "method": field(recorded, "method"), "url": url },
        "body": body, "maxResponseBytes": if oversized { 5 } else { 64 },
    });
    let text = if oversized {
        "abcdef"
    } else {
        field(fixture, "text").as_str().unwrap_or_default()
    };
    let (wire, reply) = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(
            serve_request(&listener, text.to_owned()),
            provider_copilot::run(host, signal, &request),
        )
    })
    .await?;
    let (headers, wire_body) = wire?;
    assert!(headers.starts_with(&format!("POST {path} HTTP/1.1\r\n")));
    assert_eq!(Some(std::str::from_utf8(&wire_body)?), body.as_str());
    if oversized {
        let Err(fault) = reply else {
            return Err(io::Error::other("expected oversized response to fail").into());
        };
        let recorded = field(fixture, "oversized");
        assert_eq!(field(&fault, "type"), field(recorded, "name"));
        assert_eq!(field(&fault, "message"), field(recorded, "message"));
    } else {
        assert_eq!(reply, Ok(field(fixture, "text").clone()));
    }
    Ok(())
}
