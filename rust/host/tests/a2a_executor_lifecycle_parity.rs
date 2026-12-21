#![cfg(feature = "companion-a2a")]

use ai_agent_sdk::{
    TokioHost,
    core::{
        a2a::executor::execute,
        io::{AbortController, HostError},
    },
};
use serde_json::{Value, json};
use std::{cell::RefCell, io, rc::Rc};

#[tokio::test(flavor = "current_thread")]
async fn replays_typescript_a2a_executor_lifecycle() -> Result<(), Box<dyn std::error::Error>> {
    let cases: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/a2a/executor-lifecycle.json"
    ))?;
    for case in cases {
        let mode = case.get("mode").and_then(Value::as_str).unwrap_or_default();
        let trace = Rc::new(RefCell::new(Vec::new()));
        let host = fixture_host(mode, &trace)?;
        execute(&host, &AbortController::new().signal())
            .await
            .map_err(|error| io::Error::other(error.to_string()))?;
        assert_eq!(Some(&json!(*trace.borrow())), case.get("trace"));
    }
    Ok(())
}

fn fixture_host(mode: &str, trace: &Rc<RefCell<Vec<&'static str>>>) -> Result<TokioHost, HostError> {
    let fail_at = match mode {
        "acquire" => "acquire",
        "publish" => "publishWorking",
        "canceled" | "run" => "runSession",
        _ => "",
    };
    let canceled = mode == "canceled";
    let mut host = TokioHost::new()?;
    for step in [
        "acquire",
        "publishWorking",
        "runSession",
        "succeed",
        "abort",
        "fail",
        "reportError",
        "publishFailure",
        "release",
        "taskAborted",
        "taskCanceled",
    ] {
        let trace = Rc::clone(trace);
        host = host.with_callback(step, async move |payload, _| {
            let mut trace = trace.borrow_mut();
            if matches!(step, "taskAborted" | "taskCanceled") {
                return Ok(json!(canceled));
            }
            if matches!(step, "fail" | "reportError" | "publishFailure") {
                assert_eq!(payload, "recorded error");
            }
            if step == "acquire" {
                trace.extend(["access", "budget"]);
            }
            if step == "release" {
                trace.push("dispose");
            }
            if step == "release" && fail_at == "acquire" {
                return Ok(Value::Null);
            }
            trace.push(step);
            if step == fail_at {
                Err(HostError::Callback(json!("recorded error")))
            } else {
                Ok(Value::Null)
            }
        });
    }
    Ok(host)
}
