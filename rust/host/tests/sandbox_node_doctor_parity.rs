use ai_agent_sdk_core::sandbox::node::doctor::diagnose;
use serde_json::Value;
use std::convert::Infallible;

#[test]
fn diagnosis_matches_the_typescript_recording() -> Result<(), Box<dyn std::error::Error>> {
    let fixture: Vec<Value> =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/sandbox-node/doctor.json"))?;
    for case in fixture {
        let platform = case.get("platform").and_then(Value::as_str).ok_or("platform")?;
        let available = case.get("available").and_then(Value::as_str);
        let mut observed = Vec::new();
        let report = diagnose(platform, |runner| {
            observed.push(runner.to_owned());
            Ok::<_, Infallible>(Some(runner) == available)
        })?;
        assert_eq!(Some(&report), case.get("result"));
        let expected = case
            .get("calls")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|call| call.get("id").and_then(Value::as_str))
            .collect::<Vec<_>>();
        assert_eq!(observed, expected);
    }
    Ok(())
}
