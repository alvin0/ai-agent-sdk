use std::{error::Error, io};

use ai_agent_sdk::core::composition::dispatch;
use serde_json::{Value, json};

#[test]
fn provider_activation_replays_the_typescript_cleanup_order() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/activation-cleanup.json"
    ))?;
    let mut trace = Vec::new();
    let mut report = Value::Null;
    for action in ["install", "cleanup"] {
        let input = if action == "install" {
            json!(2)
        } else {
            json!({"id": "provider-0", "embedding": true})
        };
        let input = json!({"action": action, "input": input});
        report = dispatch("providerActivation", &input, &mut |effect, payload| {
            Ok(replay_effect(&mut trace, effect, &payload))
        })
        .map_err(|error| io::Error::other(error.to_string()))?;
    }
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
        ("beginCleanup" | "cleanupCount", _) => return json!(2),
        ("hasCleanup", _) => return json!(true),
        ("expired", _) => return json!(false),
        ("invokeCleanup", _) => {
            trace.extend(["cleanup", "get:then", "call:then"]);
            return json!(true);
        }
        _ => {}
    }
    Value::Null
}
