use ai_agent_sdk::core::{io::bridge::sync_policy::Fault, observation};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Recording {
    input: Value,
    output: Value,
}

#[test]
fn replays_the_typescript_unsampled_span_snapshot() -> Result<(), Box<dyn std::error::Error>> {
    let recording: Recording = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/observation/span-snapshot.json"
    ))?;
    let packet = json!({
        "correlation":recording.input.get("correlation"),
        "traceparent":recording.input.get("traceparent"),
        "hasEnd":true,
    });
    let snapshot = observation::dispatch("spanPacket", &packet, &mut |kind, _| Err(Fault::invalid(kind)))?;
    assert_eq!(snapshot, recording.output);
    Ok(())
}
