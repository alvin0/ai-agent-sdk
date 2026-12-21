use ai_agent_sdk_core::node::mcp_client;
use serde_json::Value;

#[test]
fn recorded_stdio_validation_and_startup_failure() -> Result<(), Box<dyn std::error::Error>> {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/mcp-node/stdio.json"))?;
    for case in fixture.get("commands").and_then(Value::as_array).into_iter().flatten() {
        let command = case.get("command").and_then(Value::as_str).ok_or("command")?;
        let error = mcp_client::validate_command(command).err().unwrap_or(Value::Null);
        assert_eq!(Some(&error), case.get("error"));
    }
    for case in fixture.get("failures").and_then(Value::as_array).into_iter().flatten() {
        let status = case.get("failureStatus").and_then(Value::as_str);
        let (stage, evidence) = mcp_client::startup_failure(status);
        assert_eq!(Some(stage), case.get("stage").and_then(Value::as_str));
        assert_eq!(Some(&evidence), case.get("evidence"));
    }
    Ok(())
}
