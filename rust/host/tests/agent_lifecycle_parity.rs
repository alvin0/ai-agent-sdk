use ai_agent_sdk::{
    TokioHost,
    core::{
        agent_definition::{policy, run},
        io::{AbortSignal, Value},
    },
};
use serde_json::json;
use std::{cell::RefCell, error::Error, io, rc::Rc};

#[tokio::test(flavor = "current_thread")]
async fn startup_and_resume_lifecycle_match_the_typescript_recording() -> Result<(), Box<dyn Error>> {
    let expected: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/agent-definition/session.json"
    ))?;
    let notifications = Rc::new(RefCell::new(Vec::new()));
    let opened = Rc::clone(&notifications);
    let mut host = TokioHost::new()?.with_callback("start", async move |_, _| {
        opened.borrow_mut().push("start");
        Ok(Value::Null)
    });
    for effect in ["ready", "first", "hasSystem"] {
        host = host.with_callback(effect, async |_, _| Ok(json!(true)));
    }
    for effect in ["hasOverlay", "isWorker"] {
        host = host.with_callback(effect, async |_, _| Ok(json!(false)));
    }
    for effect in [
        "checkAbort",
        "assertOpen",
        "track",
        "assertRunning",
        "systemLoaded",
        "switch",
    ] {
        host = host.with_callback(effect, async |_, _| Ok(Value::Null));
    }
    let mut end = |effect: &str, _: Value| {
        if effect == "fireEnd" {
            notifications.borrow_mut().push("end");
        }
        Ok(json!(effect == "takeIdentity"))
    };
    for _ in 0..2 {
        run(
            &host,
            &AbortSignal::default(),
            json!({"operation": "hookLifecycleBegin"}),
        )
        .await
        .map_err(|error| io::Error::other(error.to_string()))?;
        policy("hookLifecycleEnd", &json!("close"), &mut end).map_err(|fault| io::Error::other(fault.message))?;
    }
    assert_eq!(Some(&json!(*notifications.borrow())), expected.get("hooks"));
    Ok(())
}
