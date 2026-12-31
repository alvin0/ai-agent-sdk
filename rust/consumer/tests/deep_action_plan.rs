//! Replay the 0.1.19 definition checks and the deduplicated tool grant.
use ai_agent_sdk::{ActionFusion, ActionFusionStep};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Case {
    names: Vec<String>,
    allow: Option<Vec<String>>,
    calls: Option<u16>,
    message: Option<String>,
}

#[test]
fn child_permissions_are_unique_but_every_step_consumes_a_call() -> Result<(), Box<dyn std::error::Error>> {
    let cases: Vec<Case> = serde_json::from_str(include_str!("deep_action_plan.json"))?;
    assert_eq!(cases.len(), 7);
    for row in cases {
        let steps = row
            .names
            .iter()
            .map(|name| ActionFusionStep::new(name, |_, _| Ok(Value::Null)));
        match ActionFusion::new("apply", "Check the plan", json!({"type":"object"}), steps) {
            Ok(fusion) => {
                assert_eq!(row.message, None);
                let allowed: Vec<_> = fusion.allowed_tools().map(str::to_owned).collect();
                assert_eq!(Some(allowed), row.allow);
                assert_eq!(Some(fusion.max_calls()), row.calls);
            }
            Err(error) => {
                assert_eq!(Some(error.message), row.message);
                assert_eq!(row.allow, None);
                assert_eq!(row.calls, None);
            }
        }
    }
    Ok(())
}

#[test]
fn program_publication_preserves_a_tool_failure_without_its_display_prefix() {
    use ai_agent_sdk::{Error, code_mode::CodeModeError};
    let failure = Error::Tool {
        code: "INVALID_RESULT".into(),
        message: "child returned no value".into(),
    };
    assert_eq!(
        CodeModeError::from(failure),
        CodeModeError::new("INVALID_RESULT", "child returned no value")
    );
    assert_eq!(
        CodeModeError::from(Error::host("not published")),
        CodeModeError::new("TOOL_FAILED", "not published")
    );
}
