use ai_agent_sdk_core::provider_openai::decision_defaults::{DECISION_PLUGIN_ID, DECISION_ROUTE};
use serde::Deserialize;

#[derive(Deserialize)]
struct Fixture {
    input: Input,
    id: String,
    routes: Vec<String>,
}

#[derive(Deserialize)]
struct Input {
    id: Option<String>,
    routes: Option<Vec<String>>,
}

#[test]
fn replays_openai_decision_plugin_defaults() -> Result<(), Box<dyn std::error::Error>> {
    let fixtures: Vec<Fixture> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/provider-openai/decision-plugin.json"
    ))?;
    for fixture in fixtures {
        assert_eq!(fixture.input.id.as_deref().unwrap_or(DECISION_PLUGIN_ID), fixture.id);
        assert_eq!(
            fixture.input.routes.unwrap_or_else(|| vec![DECISION_ROUTE.to_owned()]),
            fixture.routes
        );
    }
    Ok(())
}
