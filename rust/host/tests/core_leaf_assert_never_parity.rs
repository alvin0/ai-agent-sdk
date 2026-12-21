use ai_agent_sdk::core::leaf;
use serde_json::{Value, json};

#[test]
fn assert_never_matches_typescript_recording() -> Result<(), Box<dyn std::error::Error>> {
    let rows: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/primitives/assert-never.json"
    ))?;
    for row in rows {
        let input = json!({"value": row.get("rendered"), "context": row.get("context")});
        let actual = leaf::dispatch("assertNeverMessage", &input, &mut |_, _| Ok(Value::Null))?;
        assert_eq!(Some(&actual), row.get("message"));
    }
    Ok(())
}
