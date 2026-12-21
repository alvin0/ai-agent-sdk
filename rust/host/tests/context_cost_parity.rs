use ai_agent_sdk::core::memory::estimate_context_cost;
use serde::Deserialize;
use std::error::Error;

#[derive(Deserialize)]
struct Recording {
    words: Vec<f64>,
    total: f64,
    estimates: Vec<f64>,
}

#[test]
fn replays_typescript_context_estimates() -> Result<(), Box<dyn Error>> {
    let fixtures: Vec<Recording> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/memory/token-estimator.json"
    ))?;
    for fixture in fixtures {
        let costs = estimate_context_cost(&fixture.words)?;
        let (total, estimates) = costs.split_first().ok_or("missing total")?;
        assert_eq!(*total, fixture.total);
        assert_eq!(estimates, fixture.estimates);
    }
    Ok(())
}
