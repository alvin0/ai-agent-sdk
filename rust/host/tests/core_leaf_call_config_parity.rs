use ai_agent_sdk::core::leaf;
use serde_json::Value;

#[test]
fn call_config_matches_typescript_recording() -> Result<(), Box<dyn std::error::Error>> {
    let rows: Vec<Value> =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/contract/call-config.json"))?;
    for row in rows {
        let actual = leaf::dispatch("callConfigEquals", &Value::Null, &mut |_, key| {
            let key = key.as_str().unwrap_or_default();
            let left = row.get("left").and_then(|value| value.get(key));
            let right = row.get("right").and_then(|value| value.get(key));
            Ok(Value::Bool(left == right))
        })?;
        assert_eq!(Some(&actual), row.get("equal"), "{row}");
    }
    Ok(())
}
