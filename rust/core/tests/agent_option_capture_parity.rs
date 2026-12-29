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
    let fields = fixture.pointer("/session/result").ok_or("session result missing")?;
    assert_eq!(fields, &json!({}));
    assert_eq!(session_plan(fields)?, json!({"actions":[]}));
    Ok(())
}

fn session_plan(fields: &Value) -> Result<Value, Box<dyn Error>> {
    let mut effects = Vec::new();
    let result = dispatch("sessionOptions", &json!({"fields": fields}), &mut |effect, _| {
        effects.push(effect.to_owned());
        Err(json!("unexpected session options effect"))
    });
    assert!(effects.is_empty());
    result.map_err(|error| error.to_string().into())
}

#[test]
fn accepts_every_recorded_session_field_and_orders_captures() -> Result<(), Box<dyn Error>> {
    // The binding now sends all descriptors at once. The engine orders captures
    // independently of the order of the incoming metadata.
    let mut fields = serde_json::Map::new();
    for (name, _) in session_projection().into_iter().rev() {
        let kind = match name {
            "strictSkillCandidates" => "boolean",
            "onSkillDiagnostic" => "function",
            _ => "object",
        };
        fields.insert(name.into(), json!({"kind":kind}));
    }
    let plan = session_plan(&Value::Object(fields))?;
    assert_eq!(plan, json!({"actions":session_projection()}));
    Ok(())
}

fn session_projection() -> [(&'static str, &'static str); 25] {
    [
        ("conversationId", "copy"),
        ("skillCwd", "copy"),
        ("historyLimits", "copy"),
        ("ledgerLimits", "copy"),
        ("eventBufferLimits", "copy"),
        ("runtimeLimits", "copy"),
        ("compaction", "copy"),
        ("tools", "capture"),
        ("toolSources", "capture"),
        ("approvals", "capture"),
        ("spillStore", "capture"),
        ("experimentalPrograms", "capture"),
        ("userInput", "capture"),
        ("interceptors", "capture"),
        ("contextSections", "capture"),
        ("hooks", "capture"),
        ("usagePolicy", "capture"),
        ("imageRetention", "capture"),
        ("toolErrorRendering", "capture"),
        ("strictSkillCandidates", "copy"),
        ("onSkillDiagnostic", "copy"),
        ("memory", "capture"),
        ("skills", "capture"),
        ("experimentalCodeMode", "capture"),
        ("lifecycleHooks", "capture"),
    ]
}
