use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortController, HostError, Value},
        tool::{Callback, arguments, call, policy},
    },
};
use serde_json::json;
use std::error::Error;

#[tokio::test]
async fn replays_validation_and_callback_identity() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/tool/pipeline-glue.json"))?;
    let valid = "{}".encode_utf16().collect::<Vec<_>>();
    assert_eq!(
        arguments::inspect(&valid),
        arguments::Arguments::Json { start: 0, end: 2 }
    );
    let invalid = "{".encode_utf16().collect::<Vec<_>>();
    assert_eq!(
        arguments::inspect(&invalid),
        arguments::Arguments::Malformed { start: 0, end: 1 }
    );
    let error = fixture.pointer("/invalid/error").ok_or("missing argument error")?;
    assert_eq!(error.get("code"), Some(&json!("MALFORMED_ARGUMENTS")));
    assert_eq!(
        policy(
            "failure",
            &json!({ "message": error.get("message"), "code": "MALFORMED_ARGUMENTS" })
        ),
        fixture
            .get("invalid")
            .cloned()
            .ok_or("missing invalid argument result")?
    );

    let marker = json!({ "handle": 7, "name": "ToolError", "code": "FIXTURE_FATAL" });
    let rejection = marker.clone();
    let host = TokioHost::new()?.with_callback("execute", async move |input, _| {
        if input.get("fatal") == Some(&Value::Bool(true)) {
            Err(HostError::Callback(rejection.clone()))
        } else {
            Ok(json!("original"))
        }
    });
    let signal = AbortController::new().signal();
    let result = call(&host, &signal, Callback::Execute, json!({})).await?;
    assert_eq!(result, "original");
    let rejected = call(&host, &signal, Callback::Execute, json!({ "fatal": true })).await;
    let kept = matches!(rejected, Err(HostError::Callback(ref value)) if value == &marker);
    assert_eq!(fixture.get("keptIdentity"), Some(&json!(kept)));
    Ok(())
}
