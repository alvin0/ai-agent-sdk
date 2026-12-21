use super::{AbortSignal, TestResult, TokioHost, Value, dispatch, field, io, json, policy_error, serve, text};
use ai_agent_sdk::core::provider_codex::{http::Exchange, rotate_credentials};
use std::{cell::RefCell, rc::Rc};
use tokio::net::TcpListener;

#[tokio::test(flavor = "current_thread")]
async fn codex_auth_matches_typescript_recording() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/parity/provider-codex/auth-glue.json"
    ))?;
    let host = TokioHost::new()?;
    let client = "fixture-client";
    let credential = "offline-credential-fixture";
    device_code(&host, &fixture, client).await?;

    let body = dispatch("codex.refreshBody", &json!([client, credential]), &mut |_, _| {
        Ok(Value::Null)
    })
    .map_err(policy_error)?;
    let body = body.as_str().ok_or_else(|| io::Error::other("missing refresh body"))?;
    let updated = format!("{credential}-updated");
    let parsed = exchange(
        &host,
        field(&fixture, "/requests/1")?,
        body,
        &json!({ "access_token": updated }),
    )
    .await?;
    let tokens = dispatch("codex.refreshTokens", &parsed, &mut |effect, _| {
        Ok(if effect == "current" {
            json!(credential)
        } else {
            Value::Null
        })
    })
    .map_err(policy_error)?;
    let trace = Rc::new(RefCell::new(Vec::new()));
    let rotation = rotation_host(&trace, credential)?;
    let snapshot = json!({ "revision": "0", "refreshToken": credential });
    for _ in 0..2 {
        rotate_credentials(&rotation, &snapshot, &AbortSignal::default())
            .await
            .map_err(|_| io::Error::other("credential rotation did not settle"))?;
    }
    assert_eq!(&*trace.borrow(), &["latest", "request", "commit", "latest", "winner"]);
    let facts = json!({
        "updated": tokens.get("access_token") == Some(&json!(updated)),
        "retainedRefresh": tokens.get("refresh_token") == Some(&json!(credential)),
        "retainedId": tokens.get("id_token") == Some(&json!(credential)),
        "account": field(&tokens, "/account_id")?,
    });
    assert_eq!(json!([facts.clone(), facts]), *field(&fixture, "/verify")?);
    Ok(())
}

async fn device_code(host: &TokioHost, fixture: &Value, client: &str) -> TestResult {
    let device_body = json!({ "client_id": client }).to_string();
    let parsed = exchange(
        host,
        field(fixture, "/requests/0")?,
        &device_body,
        field(fixture, "/deviceReply")?,
    )
    .await?;
    let facts = json!(["https://auth.example.invalid", parsed]);
    let code = dispatch("codex.deviceCode", &facts, &mut |_, _| Ok(Value::Null)).map_err(policy_error)?;
    let device = field(fixture, "/device")?;
    for key in ["/verificationUrl", "/userCode", "/deviceAuthId"] {
        assert_eq!(field(&code, key)?, field(device, key)?);
    }
    assert_eq!(
        field(&code, "/intervalSeconds")?.as_f64(),
        field(device, "/intervalSeconds")?.as_f64()
    );
    Ok(())
}

async fn exchange(
    host: &TokioHost,
    record: &Value,
    body: &str,
    reply: &Value,
) -> Result<Value, Box<dyn std::error::Error>> {
    let path = text(record, "/path")?;
    let method = text(record, "/method")?;
    let content = text(record, "/contentType")?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}{path}", listener.local_addr()?);
    let task: Exchange = serde_json::from_value(json!({
        "url": url, "method": method, "headers": [["content-type", content]],
        "body": body, "what": "OAuth", "mode": "json", "timeoutMs": 1_000,
    }))?;
    let server = tokio::spawn(serve(listener, reply.to_string(), "application/json", body.len()));
    let result = task.run(host, &AbortSignal::default()).await;
    let (line, sent) = server.await??;
    assert_eq!(line, format!("{method} {path} HTTP/1.1"));
    let redacted = std::str::from_utf8(&sent)?.replace("offline-credential-fixture", "<credential>");
    assert_eq!(redacted, text(record, "/body")?);
    Ok(result.map_err(|_| io::Error::other("Codex OAuth exchange failed"))?)
}

fn rotation_host(
    trace: &Rc<RefCell<Vec<&'static str>>>,
    credential: &'static str,
) -> Result<TokioHost, Box<dyn std::error::Error>> {
    let mut host = TokioHost::new()?;
    for effect in ["latest", "request", "commit", "winner"] {
        let trace = Rc::clone(trace);
        host = host.with_callback(effect, async move |_, _| {
            let revision = if trace.borrow().contains(&"commit") { "1" } else { "0" };
            trace.borrow_mut().push(effect);
            Ok(if effect == "latest" {
                json!({ "revision": revision, "refreshToken": credential })
            } else {
                Value::Null
            })
        });
    }
    Ok(host)
}

#[test]
fn field_rejection_matches_typescript_recording() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/parity/provider-http/field-fallback.json"
    ))?;
    let mut trace = vec!["opened"];
    let mut disabled = false;
    for _ in 0..2 {
        let fallback =
            dispatch("fieldFallback", &json!([disabled]), &mut |_, _| Ok(Value::Null)).map_err(policy_error)?;
        if fallback != true {
            trace.push("primary");
            disabled = dispatch("fieldFallback", &json!([disabled, true]), &mut |effect, _| {
                assert_eq!(effect, "reject");
                trace.push("original-failure");
                Ok(json!(true))
            })
            .map_err(policy_error)?
                == true;
        }
        trace.extend(["fallback", "closed"]);
    }
    assert_eq!(&json!(trace), field(&fixture, "/trace")?);
    assert_eq!(field(&fixture, "/firstValue")?, field(&fixture, "/secondValue")?);
    Ok(())
}
