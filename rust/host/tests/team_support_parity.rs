use ai_agent_sdk::core::team::member_support::{FAILURE_REASONS, wait_description};
use serde_json::Value;
use std::error::Error;

#[test]
fn replays_wake_failure_kinds_and_wait_guidance() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/team/support.json"))?;
    for record in fixture
        .get("outcomes")
        .and_then(Value::as_array)
        .ok_or("missing outcomes")?
    {
        let response = record.get("response").ok_or("missing response")?;
        let yielded = response.get("yielded").and_then(Value::as_bool) == Some(true)
            || response.pointer("/outcome/yielded").and_then(Value::as_bool) == Some(true);
        let incomplete = response.get("completed").and_then(Value::as_bool) == Some(false)
            || response.pointer("/outcome/completed").and_then(Value::as_bool) == Some(false);
        let reason = response
            .pointer("/outcome/reason/kind")
            .or_else(|| response.pointer("/stopReason/kind"));
        let kind = reason.and_then(Value::as_str).unwrap_or("unknown");
        let failed = !yielded && (incomplete || FAILURE_REASONS.contains(&kind));
        let recorded_failure = record.get("failure").and_then(Value::as_str);
        let fallback = format!("member run did not complete ({kind})");
        let message = response
            .pointer("/outcome/reason/failure/message")
            .and_then(Value::as_str)
            .unwrap_or(&fallback);
        assert_eq!(recorded_failure, failed.then_some(message));
    }
    for record in fixture
        .get("timeouts")
        .and_then(Value::as_array)
        .ok_or("missing timeouts")?
    {
        let options = record.get("options").ok_or("missing options")?;
        let timeout = options.get("waitTimeoutMs").and_then(Value::as_u64);
        let min = options
            .get("minWaitTimeoutMs")
            .and_then(Value::as_u64)
            .unwrap_or(100)
            .min(timeout.unwrap_or(u64::MAX));
        let description = wait_description(timeout.map(|n| n.to_string()).as_deref(), &min.to_string());
        assert_eq!(
            record.get("description").and_then(Value::as_str),
            Some(description.as_str())
        );
        assert_eq!(
            record.pointer("/values/minWaitTimeoutMs").and_then(Value::as_u64),
            Some(min)
        );
    }
    Ok(())
}
