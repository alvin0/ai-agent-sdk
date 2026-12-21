use ai_agent_sdk::{
    TokioHost,
    core::{
        composition::Attempt,
        io::{AbortController, Host, HostError},
    },
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Recording {
    boundary: String,
    events: Vec<String>,
    current: Value,
    aborted: bool,
    settled: Value,
    closed: Value,
}

#[tokio::test(flavor = "current_thread")]
async fn replays_the_typescript_in_flight_delivery_seal() -> Result<(), Box<dyn std::error::Error>> {
    let recording: Recording = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/delivery-seal.json"
    ))?;
    let host = TokioHost::new()?;
    let spec = json!({"boundary": recording.boundary, "events": recording.events, "runs": []});
    let mut attempt = Attempt::new_json(&spec.to_string())?;
    assert_eq!(attempt.apply("current", &json!(false)), recording.current);
    assert_eq!(attempt.apply("send", &json!(false)), Value::Null);

    let cancellation = AbortController::new();
    let signal = cancellation.signal();
    let (result, ()) = tokio::join!(host.sleep(1000, &signal), async {
        assert_eq!(attempt.apply("seal", &Value::Null), json!(true));
        cancellation.abort("Observation delivery is closed");
    });
    assert_eq!(matches!(result, Err(HostError::Aborted(_))), recording.aborted);
    assert_eq!(
        attempt.apply("settle", &json!({"outcome": "aborted"})),
        recording.settled
    );
    assert_eq!(attempt.apply("send", &json!(false)), recording.closed);
    Ok(())
}
