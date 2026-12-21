use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortController, HostError},
        testkit::run_embedding,
    },
};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc};

#[tokio::test(flavor = "current_thread")]
async fn replays_typescript_embedding_schedule() -> Result<(), Box<dyn std::error::Error>> {
    let cases: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/testkit/embedding-schedule.json"
    ))?;
    for case in cases {
        let trace = Rc::new(RefCell::new(Vec::new()));
        let host = fixture_host(&case, &trace)?;
        let outcome = run_embedding(&host, &AbortController::new().signal()).await;
        match outcome {
            Err(HostError::Callback(error)) => assert_eq!(Some(&error), case.get("error")),
            other => assert_eq!(other?, Value::Null),
        }
        assert_eq!(Some(&json!(*trace.borrow())), case.get("visited"));
    }
    Ok(())
}

fn fixture_host(case: &Value, trace: &Rc<RefCell<Vec<Value>>>) -> Result<TokioHost, HostError> {
    let visited = Rc::clone(trace);
    let fail_at = case.get("failing").cloned().unwrap_or_default();
    let error = case.get("error").cloned().unwrap_or_default();
    Ok(
        TokioHost::new()?.with_callback("testkit.embeddingCheck", async move |id, _| {
            let failed = id == fail_at;
            visited.borrow_mut().push(id);
            if failed {
                Err(HostError::Callback(error.clone()))
            } else {
                Ok(Value::Null)
            }
        }),
    )
}
