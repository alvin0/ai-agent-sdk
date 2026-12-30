//! Operation records share the public logger's schema and validation bounds.
use ai_agent_sdk::{IntegrationOperation, IntegrationStatus, InvalidIntegrationEvidence, OperationEvidence};
use serde_json::{Value, json};
use std::time::Duration;

fn observed(result: Result<OperationEvidence, InvalidIntegrationEvidence>) -> Value {
    match result {
        Ok(record) => json!(record),
        Err(error) => json!(error.to_string()),
    }
}

#[test]
fn metadata_and_attempt_bounds_match_the_public_logger() -> Result<(), Box<dyn std::error::Error>> {
    let expected: Vec<Value> = serde_json::from_str(include_str!("integration.json"))?;
    let op = IntegrationOperation::new("example", "read", "request");
    let attempt = op.attempt("a", 1);
    let valid = Duration::from_micros(2500);
    let rows = [
        op.start(),
        attempt.start(),
        attempt.terminal(IntegrationStatus::Error, valid, Some("FAIL")),
        op.terminal(IntegrationStatus::Success, Duration::ZERO, None),
        IntegrationOperation::new("é".repeat(32), "read", "request").start(),
        IntegrationOperation::new("é".repeat(33), "read", "request").start(),
        IntegrationOperation::new("example", "read", " ").start(),
        IntegrationOperation::new("example", "x".repeat(65), "request").start(),
        op.attempt("a", 0).start(),
        op.attempt("a", 1_u64 << 53).start(),
        op.attempt("", 1).start(),
    ];
    let mut actual = rows.map(observed).to_vec();
    let mut invalid = json!(attempt.terminal(IntegrationStatus::Error, valid, Some("FAIL"))?);
    invalid
        .as_object_mut()
        .ok_or("record")?
        .insert("durationMs".into(), json!(-1));
    let failure = serde_json::from_value::<OperationEvidence>(invalid)
        .err()
        .ok_or("negative duration")?;
    actual.push(json!(failure.to_string()));
    actual.push(observed(attempt.terminal(IntegrationStatus::Error, valid, Some(""))));
    actual.push(observed(
        IntegrationOperation::new("\u{e000}".repeat(22), "read", "request").start(),
    ));
    let mut start = json!(op.start()?);
    start
        .as_object_mut()
        .ok_or("record")?
        .insert("kind".into(), json!({"logical-start":null}));
    let mut terminal = json!(attempt.terminal(IntegrationStatus::Error, valid, Some("FAIL"))?);
    terminal
        .as_object_mut()
        .ok_or("record")?
        .insert("status".into(), json!({"error":null}));
    actual.extend([start, terminal].map(|record| observed(OperationEvidence::try_from(record))));
    assert_eq!(actual, expected);
    Ok(())
}
