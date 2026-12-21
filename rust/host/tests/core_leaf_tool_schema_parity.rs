use ai_agent_sdk::core::leaf;
use serde_json::Value;

#[test]
fn native_tool_predicate_matches_typescript_recording() -> Result<(), Box<dyn std::error::Error>> {
    let rows: Vec<Value> =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/contract/native-tool.json"))?;
    for row in rows {
        let tag = row.get("input").and_then(|value| value.get("type"));
        let actual = leaf::dispatch("isNativeToolSchema", &Value::Null, &mut |kind, _| {
            Ok(if kind == "hasType" {
                Value::Bool(tag.is_some())
            } else {
                tag.cloned().unwrap_or(Value::Null)
            })
        })?;
        assert_eq!(Some(&actual), row.get("native"));
    }
    Ok(())
}
