use ai_agent_sdk_core::node::auth_oauth_environment::{
    ANTIGRAVITY_CLIENT_ID_ENV, ANTIGRAVITY_CLIENT_SECRET_ENV, should_check_client_match, use_environment_secret,
};
use serde_json::Value;

#[test]
fn accepts_an_environment_secret_for_the_recorded_client_identity() -> Result<(), Box<dyn std::error::Error>> {
    let fixture: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/auth-node/antigravity-oauth-env.json"
    ))?;
    for case in fixture {
        let explicit_id = case.pointer("/options/clientId").and_then(Value::as_str);
        let env = case.get("env").ok_or("environment")?;
        let environment_id = env
            .get(ANTIGRAVITY_CLIENT_ID_ENV)
            .and_then(Value::as_str)
            .map(str::trim);
        let check = should_check_client_match(explicit_id.is_some(), environment_id.is_some());
        let use_secret = use_environment_secret(check, explicit_id == environment_id);
        let explicit_secret = case.pointer("/options/clientSecret").and_then(Value::as_str);
        let env_secret = || {
            env.get(ANTIGRAVITY_CLIENT_SECRET_ENV)
                .and_then(Value::as_str)
                .map(|value| value.trim_matches(|ch| matches!(ch, ' ' | '\t' | '\r' | '\n' | '\u{feff}')))
        };
        let secret = explicit_secret.or_else(|| use_secret.then(env_secret).flatten());
        assert_eq!(secret, case.pointer("/output/clientSecret").and_then(Value::as_str));
    }
    Ok(())
}
