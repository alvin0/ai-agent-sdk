use super::{AbortSignal, TcpListener, TestResult, Value, field, json, provider_http, text};
use std::{cell::RefCell, rc::Rc};

#[tokio::test(flavor = "current_thread")]
async fn raw_session_matches_typescript_attempt_evidence() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/parity/provider-http/raw-session.json"
    ))?;
    let path = text(&fixture, "/requests/0/path")?;
    let encoded = text(&fixture, "/requests/0/body")?;
    let response = text(&fixture, "/chunks/0")?;
    let session = field(&fixture, "/sessions/0")?.clone();
    let evidence = field(&fixture, "/outcomes/0")?.clone();
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let host = super::request_host(&listener, path, encoded)?;
    let attempt = json!({"attemptId": session.get("attemptId")});
    let captured = Rc::new(RefCell::new(Value::Null));
    let outcome = Rc::clone(&captured);
    let reports = evidence.clone();
    let host = host
        .with_callback("startAttempt", async move |_, _| Ok(attempt.clone()))
        .with_callback("decodeRaw", async move |payload, _| {
            Ok(decode(&payload, &session, &reports))
        })
        .with_callback("endAttempt", async move |payload, _| {
            *outcome.borrow_mut() = json!({
                "status": payload.get("status"), "dispatchState": payload.get("dispatchState"),
                "reported": payload.get("reported"), "usageFinal": payload.get("usageFinal"),
            });
            Ok(Value::Null)
        });
    let server = tokio::spawn(super::serve(
        listener,
        response.to_owned(),
        "application/json",
        encoded.len(),
    ));
    let plan = serde_json::from_value(json!({
        "displayName": "Fixture", "provider": "fixture", "model": "fixture-model",
        "headers": [["content-type", "application/json"]],
        "raw": true, "admission": true, "requestTimeoutMs": 5000,
        "maxRequestBytes": 4096, "maxErrorBodyBytes": 4096, "limits": {},
    }))?;
    let mut draws = 0;
    provider_http::run(&host, plan, &AbortSignal::default(), async |_, _| {
        draws += 1;
        Ok(())
    })
    .await
    .map_err(super::value_error)?;
    let (head, body) = server.await??;
    assert_eq!(head, format!("POST {path} HTTP/1.1"));
    assert_eq!(body, encoded.as_bytes());
    assert_eq!(draws, 1);
    assert_eq!(*captured.borrow(), evidence);
    Ok(())
}

fn decode(payload: &Value, session: &Value, reports: &Value) -> Value {
    if payload.is_null() {
        return json!({"done": true, "status": reports.get("status")});
    }
    let path = payload
        .get("url")
        .and_then(Value::as_str)
        .and_then(|url| url.splitn(4, '/').last());
    assert_eq!(
        path.map(|path| format!("/{path}")),
        session.get("path").and_then(Value::as_str).map(str::to_owned)
    );
    assert_eq!(payload.get("providerRequestId"), session.get("requestId"));
    assert_eq!(payload.get("attemptId"), session.get("attemptId"));
    json!({"done": false, "reported": reports.get("reported"), "usageFinal": reports.get("usageFinal")})
}
