use ai_agent_sdk::core::public_types::event_defaults::{
    DEFAULT_STOP_CONTINUATION_LIMIT, DEFAULT_TIMEOUT_MS, EVENT_NAMES, MATCH_FIELDS,
};
use serde_json::{Map, Value, json};

#[test]
fn hook_contract_matches_typescript() -> Result<(), Box<dyn std::error::Error>> {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/agent-hooks/events.json"))?;
    let match_fields = MATCH_FIELDS
        .iter()
        .map(|&(event, field)| (event.to_owned(), Value::from(field)))
        .collect::<Map<_, _>>();
    assert_eq!(fixture.get("eventNames"), Some(&json!(EVENT_NAMES)));
    assert_eq!(fixture.get("matchFields"), Some(&Value::Object(match_fields)));
    assert_eq!(fixture.get("timeoutMs"), Some(&json!(DEFAULT_TIMEOUT_MS)));
    assert_eq!(
        fixture.get("continuationLimit"),
        Some(&json!(DEFAULT_STOP_CONTINUATION_LIMIT))
    );
    Ok(())
}
