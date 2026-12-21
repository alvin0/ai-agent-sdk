use ai_agent_sdk::{
    TokioHost,
    core::{
        agent_definition::{policy, run},
        composition::admit_runtime_session,
        io::{AbortSignal, HostError, Value},
    },
};
use serde_json::json;
use std::{cell::RefCell, error::Error, io, rc::Rc};

#[tokio::test(flavor = "current_thread")]
async fn early_return_preserves_abort_through_run_publication() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/agent-definition/run-handle-glue.json"
    ))?;
    let failure = json!({"message": "agent event consumer stopped"});
    let terminal = Rc::new(RefCell::new(Vec::new()));
    let thrown = failure.clone();
    let mut host = TokioHost::new()?
        .with_callback("loadRuntime", async |_, _| Ok(Value::Null))
        .with_callback("reportTools", async |_, _| Ok(Value::Null))
        .with_callback("hasLifecycle", async |_, _| Ok(Value::Bool(false)))
        .with_callback("prepareSkills", async |_, _| Ok(Value::Null))
        .with_callback("appendInput", async |_, _| Ok(Value::Null))
        .with_callback("checkModality", async |_, _| Ok(Value::Bool(false)))
        .with_callback("pumpEvents", async |_, _| Ok(Value::Null))
        .with_callback("verifyEnd", async move |_, _| Err(HostError::Callback(thrown.clone())))
        .with_callback("workFailure", async move |payload, _| {
            assert_eq!(payload, failure);
            Ok(Value::Bool(true))
        })
        .with_callback("facts", async |_, _| Ok(json!({"aborted": true})))
        .with_callback("finishLifecycle", async |payload, _| {
            assert_eq!(payload, json!({"threw": true, "failed": false, "oneShot": false}));
            Ok(Value::Null)
        })
        .with_callback("drain", async |_, _| Ok(Value::Null))
        .with_callback("terminalOpen", async |_, _| Ok(Value::Bool(true)))
        .with_callback("preparePublication", async |_, _| Ok(Value::Null))
        .with_callback("claimTerminal", async |_, _| Ok(Value::Bool(true)));
    for step in ["report", "publish", "release"] {
        let events = Rc::clone(&terminal);
        host = host.with_callback(step, async move |_, _| {
            events.borrow_mut().push(step);
            Ok(Value::Null)
        });
    }
    run(&host, &AbortSignal::default(), json!({"operation": "sessionRun"}))
        .await
        .map_err(|fault| io::Error::other(fault.to_string()))?;
    let status = policy(
        "sessionPublicationStatus",
        &json!({"aborted": true, "failed": true}),
        &mut |_, _| Ok(Value::Null),
    )?;
    assert_eq!(Some(&status), fixture.get("status"));
    assert_eq!(*terminal.borrow(), ["report", "publish", "release"]);
    Ok(())
}

#[test]
fn runtime_session_admission_matches_the_recorded_faults() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/session-value.json"
    ))?;
    for (input, key, class) in [
        (json!({"operation": "close", "active": true}), "activeClose", "Error"),
        (
            json!({"operation": "idle", "aborted": true}),
            "abortedIdle",
            "AgentSdkError",
        ),
        (json!({"operation": "open", "closing": true}), "closed", "AgentSdkError"),
    ] {
        let result = admit_runtime_session(&input);
        let fault = result
            .err()
            .ok_or_else(|| io::Error::other("Expected a runtime session fault"))?;
        let error = if class == "Error" {
            json!({"name": fault.name, "message": fault.message})
        } else {
            json!({"name": class, "code": fault.name})
        };
        assert_eq!(Some(&error), fixture.get(key));
    }
    Ok(())
}
