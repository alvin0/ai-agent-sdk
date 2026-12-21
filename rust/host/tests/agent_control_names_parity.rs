use ai_agent_sdk::core::{
    accounting::operation_kinds::OPERATION_KINDS,
    agent_mode::control_names::{
        COMPLETE, REQUEST_USER_INPUT, UNCHANGED_ANSWER_MARKER, is_mode_control, is_top_level_control,
    },
    tool::limits::{DEFINITION_LIMITS, DUPLICATE_TOOL, INVALID_TOOL, UNKNOWN_TOOL_FILTER},
};
use serde_json::{Value, json};

#[test]
fn control_names_and_operation_kinds_match_typescript() -> Result<(), Box<dyn std::error::Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/deep-mode/control-names.json"
    ))?;
    assert_eq!(
        fixture.get("names"),
        Some(&json!({ "complete": COMPLETE, "requestUserInput": REQUEST_USER_INPUT }))
    );
    assert_eq!(fixture.get("marker"), Some(&json!(UNCHANGED_ANSWER_MARKER)));
    assert_eq!(fixture.get("operationKinds"), Some(&json!(OPERATION_KINDS)));
    for row in fixture.get("cases").and_then(Value::as_array).ok_or("missing cases")? {
        let input = row.get("input").and_then(Value::as_str).unwrap_or_default();
        assert_eq!(row.get("topLevel"), Some(&json!(is_top_level_control(input))));
        assert_eq!(row.get("mode"), Some(&json!(is_mode_control(input))));
    }
    Ok(())
}

#[test]
fn tool_limits_and_codes_match_typescript() -> Result<(), Box<dyn std::error::Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/tool/definition-limits.json"
    ))?;
    let limits = DEFINITION_LIMITS
        .into_iter()
        .map(|(key, limit)| (key.to_owned(), Value::from(limit)))
        .collect::<serde_json::Map<_, _>>();
    let codes = [DUPLICATE_TOOL, INVALID_TOOL, UNKNOWN_TOOL_FILTER]
        .into_iter()
        .map(|code| (code.to_owned(), Value::from(code)))
        .collect::<serde_json::Map<_, _>>();
    assert_eq!(fixture.get("limits"), Some(&Value::Object(limits)));
    assert_eq!(fixture.get("codes"), Some(&Value::Object(codes)));
    Ok(())
}
