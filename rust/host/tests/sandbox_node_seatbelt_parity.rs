#![cfg(all(feature = "companion-sandbox", unix))]

use ai_agent_sdk::{
    TokioHost,
    core::{
        io::AbortController,
        sandbox::node::{
            profile::{Profile, network_enforcement},
            seatbelt,
        },
    },
};
use serde::Deserialize;
use serde_json::Value;
use std::error::Error;

#[derive(Deserialize)]
struct Recording {
    policy: Value,
    options: Value,
    aliases: Vec<String>,
    expected: Vec<String>,
    probe: Vec<String>,
    network: String,
}

#[tokio::test]
async fn seatbelt_profiles_match_typescript_over_tokio_host() -> Result<(), Box<dyn Error>> {
    let rows: Vec<Recording> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/sandbox-node/seatbelt-profile.json"
    ))?;
    let host = TokioHost::new()?;
    let signal = AbortController::new().signal();
    for row in rows {
        let network = row
            .policy
            .get("network")
            .and_then(Value::as_str)
            .ok_or("missing network")?;
        assert_eq!(network_enforcement(network), row.network);
        assert_eq!(seatbelt::probe().as_slice(), row.probe);
        let profile = Profile::plan(row.policy, row.options, row.aliases, &mut str::cmp)?;
        assert_eq!(seatbelt::profile(&host, &signal, profile).await?, row.expected);
    }
    Ok(())
}
