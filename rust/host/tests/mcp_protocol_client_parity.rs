#![cfg(feature = "companion-mcp")]

use ai_agent_sdk::{
    TokioHost,
    core::{
        io::AbortSignal,
        mcp::{close_with_host, connect_with_host, dispatch},
    },
};
use serde_json::{Value, json};
use std::{cell::Cell, rc::Rc};

#[tokio::test(flavor = "current_thread")]
async fn replays_connection_and_close_facts() -> Result<(), Box<dyn std::error::Error>> {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/mcp/protocol-client.json"))?;
    let calls = Rc::new(Cell::new(0));
    let count = Rc::clone(&calls);
    let host = TokioHost::new()?
        .with_callback("connectCandidate", async move |candidate, _| {
            assert_eq!(candidate, 0);
            count.set(count.get() + 1);
            Ok(json!("ready"))
        })
        .with_callback("startCleanup", async |_, _| Ok(Value::Null))
        .with_callback("waitCleanup", async |_, _| Ok(Value::Null))
        .with_callback("cleanupStates", async |_, _| Ok(json!(["succeeded"])));
    let signal = AbortSignal::default();
    let admit = |facts| dispatch("connectAdmission", facts);
    let start = admit(json!({ "serverName": "fixture", "status": "idle" }));
    assert_eq!(start, Ok(json!("connect")));
    let join = admit(json!({ "serverName": "fixture", "status": "connecting", "connecting": true }));
    assert_eq!(Some(&json!(join == Ok(json!("join")))), fixture.get("joined"));
    assert!(
        connect_with_host(&host, &json!({ "candidates": 1 }), &signal)
            .await
            .is_ok()
    );
    let ready = admit(json!({ "serverName": "fixture", "status": "ready", "active": true }));
    assert_eq!(ready, Ok(json!("ready")));
    assert_eq!(Some(&json!(calls.get())), fixture.get("factories"));
    let report = close_with_host(&host, &json!({ "timeoutMs": 30_000 }), &signal).await;
    assert_eq!(report.as_ref().ok(), fixture.get("report"));
    let closed = admit(json!({ "serverName": "fixture", "status": "closed", "closed": true }));
    assert_eq!(closed.as_ref().err(), fixture.get("closed"));
    let name = dispatch(
        "toolName",
        json!({ "serverName": "fixture", "remoteName": "echo", "prefixed": true }),
    );
    assert_eq!(
        name.ok().map(|value| json!([value])).as_ref(),
        fixture.pointer("/catalog/names")
    );
    Ok(())
}
