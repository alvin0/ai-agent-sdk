use ai_agent_sdk_core::decision::default_plugin_target;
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
fn replays_typesafe_plugin_defaults() -> serde_json::Result<()> {
    let fixtures: Vec<Fixture> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/decision/typesafe-plugin.json"
    ))?;
    let (id, route) = default_plugin_target("typesafe");
    for fixture in fixtures {
        assert_eq!(fixture.input.id.as_deref().unwrap_or(id), fixture.id);
        assert_eq!(
            fixture.input.routes.unwrap_or_else(|| vec![route.to_owned()]),
            fixture.routes
        );
    }
    Ok(())
}
