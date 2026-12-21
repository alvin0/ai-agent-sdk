use ai_agent_sdk::core::leaf;
use serde_json::{Value, value::RawValue};

#[derive(serde::Deserialize)]
struct Recording {
    raw: Box<RawValue>,
    expected: Value,
}

#[test]
fn api_key_matches_typescript_recording() -> Result<(), Box<dyn std::error::Error>> {
    let rows: Vec<Recording> = serde_json::from_str(include_str!("../../../tests/fixtures/parity/http/api-key.json"))?;
    for row in rows {
        let actual = leaf::binding("normalizeApiKey", row.raw.get(), |_, _| Ok(String::new()))?;
        let actual: Value = serde_json::from_str(&actual)?;
        assert_eq!(actual.get("value"), Some(&row.expected));
    }
    Ok(())
}
