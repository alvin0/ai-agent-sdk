use ai_agent_sdk::core::{io::bridge::policy::Fault, leaf};
use serde_json::{Value, json};
use std::collections::HashMap;

#[test]
fn identity_conflicts_replay_typescript() -> Result<(), Box<dyn std::error::Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/identity-conflicts.json"
    ))?;
    for case in fixture.get("cases").and_then(Value::as_array).into_iter().flatten() {
        let words: Vec<Vec<u16>> = serde_json::from_value(case.get("words").cloned().unwrap_or_default())?;
        let expected = case.get("conflict").cloned().unwrap_or_default();
        let mut keys = HashMap::new();
        let mut words = words.into_iter();
        let result = leaf::dispatch("identityConflict", &json!(words.len()), &mut |kind, _| {
            if kind != "identity" {
                return Err(Fault::new("TypeError", "Unexpected identity effect"));
            }
            let word = words
                .next()
                .ok_or_else(|| Fault::new("TypeError", "Missing identity"))?;
            let next = keys.len();
            Ok(json!(*keys.entry(word).or_insert(next)))
        })?;
        if expected.is_null() {
            assert!(result.is_null());
        } else {
            assert_eq!(result, json!([expected.get("firstIndex"), expected.get("secondIndex")]));
        }
    }
    Ok(())
}
