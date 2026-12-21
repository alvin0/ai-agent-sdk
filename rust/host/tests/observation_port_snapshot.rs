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
    let correlation = recording.input.get("correlation").unwrap_or(&Value::Null);
    let snapshot = observation::dispatch("spanSnapshot", &Value::Null, &mut |kind, field| {
        Ok(match kind {
            "hasCorrelation" => json!(correlation.is_object()),
            "field" => correlation
                .get(field.as_str().unwrap_or_default())
                .cloned()
                .unwrap_or(Value::Null),
            "traceparent" => recording.input.get("traceparent").cloned().unwrap_or(Value::Null),
            "hasEnd" => json!(true),
            _ => return Err(Fault::invalid(kind)),
        })
    })?;
    assert_eq!(snapshot, recording.output);
    Ok(())
}
