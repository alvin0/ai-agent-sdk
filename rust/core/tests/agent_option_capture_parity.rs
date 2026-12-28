use ai_agent_sdk_core::composition::dispatch;
use serde_json::{Value, json};
use std::error::Error;

#[test]
fn replays_recorded_agent_option_capture() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/agent-option-capture.json"
    ))?;
    let cases = fixture
        .get("structured")
        .and_then(Value::as_array)
        .ok_or("structured cases missing")?;
    assert!(!cases.is_empty());
    for case in cases {
        let scenario = case.get("scenario").and_then(Value::as_str).ok_or("scenario missing")?;
        let expected = case.get("outcome").and_then(|outcome| outcome.get("error"));
        let mut effects = Vec::new();
        let result = dispatch("agentStructuredOutput", &Value::Null, &mut |effect, _| {
            effects.push(effect.to_owned());
            match (effect, scenario) {
                ("parser", "invalid-parser") => Ok(json!(false)),
                ("format", "schema-accessor") => Err(json!({"handle": 0})),
                ("object" | "schema", _) => Ok(Value::Null),
                ("parser" | "format" | "result", _) => Ok(json!(true)),
                _ => Err(json!("unexpected structured output effect")),
            }
        });
        match scenario {
            "valid" => {
                assert_eq!(result, Ok(json!(true)));
                assert_eq!(effects, ["object", "schema", "parser", "format", "result"]);
            }
            "invalid-parser" => {
                assert_eq!(result.as_ref().err(), expected);
                assert_eq!(effects, ["object", "schema", "parser"]);
            }
            "schema-accessor" => {
                assert!(expected.is_some());
                assert_eq!(result, Err(json!({"handle": 0})));
                assert_eq!(effects, ["object", "schema", "parser", "format"]);
            }
            _ => return Err("unknown structured output fixture scenario".into()),
        }
    }
    let mut projections = Vec::new();
    let result = dispatch(
        "sessionOptions",
        &json!({"present": true}),
        &mut |effect, payload| match effect {
            "keys" => Ok(json!([])),
            "readMany" => {
                projections.push(payload);
                Ok(json!({}))
            }
            "capture" => Ok(json!(0)),
            "record" => Ok(payload),
            _ => Err(json!("unexpected session options effect")),
        },
    );
    assert_eq!(projections, [session_projection()]);
    assert_eq!(result.as_ref().ok(), fixture.pointer("/session/result"));
    Ok(())
}

fn session_projection() -> Value {
    json!([
        1,
        [
            "conversationId",
            "tools",
            "toolSources",
            "skills",
            "memory",
            "skillCwd",
            "userInput",
            "approvals",
            "spillStore",
            "experimentalCodeMode",
            "experimentalPrograms",
            "interceptors",
            "contextSections",
            "hooks",
            "lifecycleHooks",
            "usagePolicy",
            "historyLimits",
            "imageRetention",
            "toolErrorRendering",
            "strictSkillCandidates",
            "onSkillDiagnostic",
            "ledgerLimits",
            "eventBufferLimits",
            "runtimeLimits",
            "compaction"
        ]
    ])
}
