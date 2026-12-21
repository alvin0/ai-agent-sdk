use ai_agent_sdk::core::observability::companion::dispatch;
#[cfg(any(feature = "companion-a2a", feature = "companion-mcp"))]
use ai_agent_sdk::{
    TokioHost,
    core::io::{AbortSignal, Host},
};
use serde_json::{Value, json};
use std::error::Error;

fn recording() -> serde_json::Result<Value> {
    serde_json::from_str(include_str!("../../../tests/fixtures/parity/testkit/m7-glue.json"))
}

#[test]
fn replays_testkit_report() -> Result<(), Box<dyn Error>> {
    let recording = recording()?;
    let report = recording.pointer("/testkit/report").ok_or("missing report")?;
    let cases = [
        json!({"id": "inert-construction", "failed": false}),
        json!({"id": "complete-usage", "failed": true, "detail": "total usage differs"}),
        json!({"id": "failure-redaction", "failed": true}),
    ];
    let checks = cases
        .iter()
        .map(|input| {
            dispatch("testkit.check", input, &mut |_, _| {
                Err(ai_agent_sdk::core::io::bridge::sync_policy::Fault::invalid(
                    "unexpected effect",
                ))
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let statuses: Vec<_> = checks.iter().map(|check| check.get("status")).collect();
    let mut actual = dispatch("testkit.report", &json!(statuses), &mut |_, _| {
        Err(ai_agent_sdk::core::io::bridge::sync_policy::Fault::invalid(
            "unexpected effect",
        ))
    })?;
    actual
        .as_object_mut()
        .ok_or("invalid report")?
        .insert("checks".into(), json!(checks));
    assert_eq!(&actual, report);
    Ok(())
}

#[cfg(feature = "companion-a2a")]
#[tokio::test]
async fn replays_a2a_redirect() -> Result<(), Box<dyn Error>> {
    use ai_agent_sdk::core::a2a::call;
    use std::io;

    let fixture = recording()?;
    let redirect = fixture.get("a2a").ok_or("missing A2A recording")?;
    let start = redirect.get("start").ok_or("missing start")?;
    let location = redirect.get("location").ok_or("missing location")?;
    let destination = location.clone();
    let host = TokioHost::new()?.with_callback("fetch", async move |request, _| {
        Ok(match request.get(1).and_then(Value::as_str) {
            Some("POST") => json!({"status": 303, "location": destination, "allowed": true}),
            _ => json!({"status": 200, "body": "result"}),
        })
    });
    let signal = AbortSignal::default();
    let first = json!([start, "POST", true, "manual"]);
    let response = host.call("fetch", first.clone(), &signal).await?;
    let target = call("redirect", std::slice::from_ref(&response)).map_err(io::Error::other)?;
    let method = call(
        "redirectMethod",
        &[json!({"status": response.get("status"), "method": "POST"})],
    )
    .map_err(io::Error::other)?;
    let second = json!([
        target.get("location"),
        if method.get("get") == Some(&Value::Bool(true)) {
            "GET"
        } else {
            "POST"
        },
        false,
        "manual"
    ]);
    let response = host.call("fetch", second.clone(), &signal).await?;
    assert_eq!(redirect.get("requestTrace"), Some(&json!([first, second])));
    assert_eq!(redirect.get("body"), response.get("body"));
    Ok(())
}

#[cfg(feature = "companion-mcp")]
#[tokio::test]
async fn replays_mcp_response_body_limit() -> Result<(), Box<dyn Error>> {
    use ai_agent_sdk::core::mcp::dispatch as mcp_dispatch;
    use std::{cell::Cell, rc::Rc};

    let fixture = recording()?;
    let body = fixture.get("mcp").ok_or("missing MCP recording")?;
    let chunks = body
        .get("chunks")
        .and_then(Value::as_array)
        .cloned()
        .ok_or("missing body chunks")?;
    let limit = body.get("limit").ok_or("missing limit")?;
    let index = Rc::new(Cell::new(0));
    let host = TokioHost::new()?.with_callback("read", async move |_, _| {
        let position = index.get();
        index.set(position + 1);
        Ok(chunks.get(position).cloned().unwrap_or_default())
    });
    let signal = AbortSignal::default();
    let first = host.call("read", Value::Null, &signal).await?;
    let second = host.call("read", Value::Null, &signal).await?;
    let len = |chunk: &Value| chunk.as_array().map_or(0, Vec::len);
    assert_eq!(body.get("first"), Some(&first));
    let result = mcp_dispatch("bodyLimit", json!({"bytes": len(&first), "limit": limit}));
    assert!(result.is_ok());
    let error = mcp_dispatch(
        "bodyLimit",
        json!({"bytes": len(&first) + len(&second), "limit": limit}),
    )
    .err()
    .ok_or("missing overflow failure")?;
    assert_eq!(body.get("overflow"), error.get("message"));
    assert_eq!(body.get("bodyCancel"), error.get("message"));
    Ok(())
}
