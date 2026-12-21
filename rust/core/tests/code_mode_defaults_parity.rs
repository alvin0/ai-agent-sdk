use ai_agent_sdk_core::code_mode;
use serde_json::{Value, json};
use std::error::Error;

#[test]
fn replays_public_code_mode_defaults() -> Result<(), Box<dyn Error>> {
    let expected: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/code-mode/default-limits.json"
    ))?;
    assert_eq!(code_mode::call("defaults", &[])?, expected);
    assert_eq!(code_mode::call("limits", &[json!({})])?, expected);
    Ok(())
}
