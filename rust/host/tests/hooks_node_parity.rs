use ai_agent_sdk::core::node;
use serde_json::{Value, json};
use std::error::Error;

#[test]
fn hook_policy_replays_typescript_wire_and_decisions() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/hooks-node/protocol.json"))?;
    let mut diagnostics = Vec::new();
    let mut call = |operation, input| {
        node::policy(operation, &input, &mut |_, value| {
            diagnostics.push(value);
            Ok(Value::Null)
        })
        .map_err(|fault| fault.to_string())
    };
    let output = call(
        "hooks.output",
        json!({ "event": fixture.get("event"), "output": fixture.get("input") }),
    )?;
    assert_eq!(Some(&output), fixture.get("output"));
    let wire = call(
        "hooks.wire",
        json!({ "fields": fixture.get("fields"), "cwd": "/project" }),
    )?;
    assert_eq!(
        Some(wire.to_string().as_str()),
        fixture.get("wire").and_then(Value::as_str)
    );
    assert_eq!(
        Some(&call(
            "hooks.plain",
            json!({ "event": "SessionStart", "text": "\u{feff}  context\n" })
        )?),
        fixture.get("plain")
    );
    assert_eq!(
        Some(&call(
            "hooks.exit",
            json!({ "event": fixture.get("event"), "reason": "exited" })
        )?),
        fixture.get("exit")
    );
    assert_eq!(Some(&json!(diagnostics)), fixture.get("diagnostics"));
    Ok(())
}
