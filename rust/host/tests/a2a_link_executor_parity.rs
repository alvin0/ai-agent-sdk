#![cfg(feature = "companion-a2a")]

use ai_agent_sdk::{
    TokioHost,
    core::{
        a2a::{call, executor::execute},
        io::{AbortSignal, Host},
    },
};
use serde_json::{Value, json};
use std::{cell::RefCell, io, rc::Rc};

#[tokio::test(flavor = "current_thread")]
async fn replays_a2a_link_requests_and_results() -> Result<(), Box<dyn std::error::Error>> {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/a2a/client-link.json"))?;
    let requests = Rc::new(RefCell::new(Vec::new()));
    let captured = Rc::clone(&requests);
    let host = TokioHost::new()?.with_callback("sendMessage", async move |request, _| {
        captured.borrow_mut().push(request);
        Ok(json!({
            "messageId": "reply", "contextId": "remote-context", "taskId": "", "role": 2,
            "parts": [{ "content": { "$case": "text", "value": "ok" } }],
        }))
    });
    let signal = AbortSignal::default();
    let mut context = Value::Null;
    for (id, content) in [("first", "hello"), ("second", "again")] {
        let request = call(
            "request",
            &[
                json!({ "messageId": id, "teamId": "team", "sender": "lead", "senderAgentId": "lead-id",
                    "content": [{ "type": "text", "text": content }] }),
                context,
                json!({ "historyLength": 3 }),
            ],
        )
        .map_err(io::Error::other)?;
        let wire = host.call("sendMessage", request, &signal).await?;
        let result = call("normalizeResult", &[wire]).map_err(io::Error::other)?;
        assert_eq!(Some(&result), fixture.get("result"));
        context = result.get("contextId").cloned().unwrap_or_default();
    }
    let expected = fixture
        .get("requests")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| item.get("request"))
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(*requests.borrow(), expected);
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn replays_a2a_executor_events_for_retained_contexts() -> Result<(), Box<dyn std::error::Error>> {
    let fixture: Vec<Value> =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/a2a/executor-session.json"))?;
    let phases = Rc::new(RefCell::new(Vec::new()));
    let working = Rc::clone(&phases);
    let completed = Rc::clone(&phases);
    let host = TokioHost::new()?
        .with_callback("acquire", async |_, _| Ok(Value::Null))
        .with_callback("publishWorking", async move |_, _| {
            working.borrow_mut().push("working");
            Ok(Value::Null)
        })
        .with_callback("runSession", async |_, _| Ok(Value::Null))
        .with_callback("succeed", async move |_, _| {
            completed.borrow_mut().push("completed");
            Ok(Value::Null)
        })
        .with_callback("release", async |_, _| Ok(Value::Null));
    let signal = AbortSignal::default();
    for id in ["first", "second", "third", "late"] {
        let admission = call(
            "taskAdmission",
            &[json!({ "taskId": id, "disposed": id == "late", "limit": 1_000 })],
        )
        .map_err(io::Error::other)?;
        let stages = if admission.is_null() {
            execute(&host, &signal)
                .await
                .map_err(|error| io::Error::other(error.to_string()))?;
            phases.take()
        } else {
            vec!["failed"]
        };
        let mut actual = Vec::new();
        for stage in stages {
            let status = call("status", &[json!(stage)]).map_err(io::Error::other)?;
            actual.push(json!([id, "statusUpdate", status.get("state")]));
        }
        let expected = fixture
            .iter()
            .filter(|row| row.get(0).and_then(Value::as_str) == Some(id) && row.get(1) == Some(&json!("statusUpdate")))
            .cloned()
            .collect::<Vec<_>>();
        assert_eq!(actual, expected);
    }
    Ok(())
}
