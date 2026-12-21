use ai_agent_sdk_core::composition::dispatch;
use serde_json::{Value, json};
use std::error::Error;

#[test]
fn replays_recorded_checkpoint_policy() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/checkpoint-policy.json"
    ))?;
    for (group, operation, left, right) in [
        ("statuses", "checkpointReportStatus", "complete", "required"),
        ("boundaries", "checkpointWeakerBoundary", "left", "right"),
    ] {
        let cases = fixture
            .get(group)
            .and_then(Value::as_array)
            .ok_or("checkpoint fixture group is missing")?;
        assert!(!cases.is_empty());
        for case in cases {
            let input = json!([case.get(left), case.get(right)]);
            let result = dispatch(operation, &input, &mut |_, _| Err(json!("unexpected host effect")));
            assert_eq!(result.as_ref().ok(), case.get("result"), "{operation}: {input}");
        }
    }
    Ok(())
}
