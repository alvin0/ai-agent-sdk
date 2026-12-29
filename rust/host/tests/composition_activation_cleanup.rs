use std::{error::Error, io};

use ai_agent_sdk::core::composition::dispatch;
use serde_json::{Value, json};

#[test]
fn provider_activation_replays_the_typescript_cleanup_order() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/activation-cleanup.json"
    ))?;
    let mut trace = Vec::new();
    let step = |action: &str, input: Value| {
        dispatch(
            "providerActivation",
            &json!({"action":action, "input":input}),
            &mut |_, _| Ok(Value::Null),
        )
        .map_err(|error| io::Error::other(error.to_string()))
    };
    let order = step("install", json!(2))?;
    for index in order.as_array().ok_or("no install order")? {
        replay_effect(&mut trace, "install", index);
    }
    let plan = step(
        "cleanup",
        json!({"count":2,"embedding":true,"callback":true,"expired":false}),
    )?;
    for index in plan
        .get("release")
        .and_then(Value::as_array)
        .ok_or("no release order")?
    {
        replay_effect(&mut trace, "releaseRoute", index);
    }
    assert_eq!(plan.get("timeout"), Some(&Value::Bool(false)));
    let pending = plan.get("invoke") == Some(&Value::Bool(true))
        && replay_effect(&mut trace, "invokeCleanup", &Value::Null) == true;
    let code = pending.then_some("PROVIDER_CLEANUP_ASYNC_UNSUPPORTED");
    let report = step("closeRow", json!({"id":"provider-0","code":code}))?;
    assert_eq!(Some(&report), fixture.get("report"));
    assert_eq!(Some(&json!(trace)), fixture.get("trace"));
    Ok(())
}

fn replay_effect(trace: &mut Vec<&'static str>, effect: &str, payload: &Value) -> Value {
    match (effect, payload.as_u64()) {
        ("install", Some(0)) => trace.push("register:first"),
        ("install", Some(1)) => trace.push("register:second"),
        ("releaseRoute", Some(0)) => trace.push("release:first"),
        ("releaseRoute", Some(1)) => trace.push("release:second"),
        ("invokeCleanup", _) => {
            trace.extend(["cleanup", "get:then", "call:then"]);
            return json!(true);
        }
        _ => {}
    }
    Value::Null
}
