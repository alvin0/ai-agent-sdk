use ai_agent_sdk_core::provider_antigravity::constants;
use serde_json::{Value, json};

#[test]
fn replays_antigravity_configuration_constants() -> serde_json::Result<()> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/provider-antigravity/config.json"
    ))?;
    assert_eq!(
        fixture,
        json!({
            "ANTIGRAVITY_AUTHORIZATION_URL": constants::AUTHORIZATION_URL,
            "ANTIGRAVITY_BASE_URL": constants::BASE_URL,
            "ANTIGRAVITY_BROWSER_CALLBACK_PATH": constants::BROWSER_CALLBACK_PATH,
            "ANTIGRAVITY_BROWSER_CALLBACK_PORT": constants::BROWSER_CALLBACK_PORT,
            "ANTIGRAVITY_SCOPES": constants::SCOPES,
            "ANTIGRAVITY_TOKEN_URL": constants::TOKEN_URL,
            "ANTIGRAVITY_USER_AGENT": constants::USER_AGENT,
        })
    );
    Ok(())
}
