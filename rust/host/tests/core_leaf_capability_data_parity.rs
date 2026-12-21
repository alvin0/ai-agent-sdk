use ai_agent_sdk::core::leaf::capability_data::{array_length, bounded_text};
use serde_json::Value;

#[test]
fn capability_data_matches_typescript_validation() -> Result<(), Box<dyn std::error::Error>> {
    let rows: Vec<Value> = serde_json::from_str(include_str!("../../../tests/fixtures/parity/capability/data.json"))?;
    for row in rows {
        let value = row.get("value").unwrap_or(&Value::Null);
        let limit = row.get("limit").and_then(Value::as_f64).ok_or("missing limit")?;
        let input = row.get("name").and_then(Value::as_str).ok_or("missing operation")?;
        let result = if input == "boundedText" {
            bounded_text(value.as_str(), limit).map(|value| Value::String(value.to_owned()))
        } else if let Some(array) = value.as_array() {
            let length = f64::from(u32::try_from(array.len())?);
            array_length(length, limit).map(|_| value.clone())
        } else {
            assert_eq!(
                row.get("error")
                    .and_then(|error| error.get("message"))
                    .and_then(Value::as_str),
                Some("Expected a composition data array")
            );
            continue;
        };
        if let Some(expected) = row.get("result") {
            assert_eq!(&result?, expected);
        } else {
            let error = result.err().ok_or("expected a capability data error")?;
            assert_eq!(Some(&serde_json::to_value(error)?), row.get("error"));
        }
    }
    Ok(())
}
