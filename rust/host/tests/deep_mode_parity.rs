use ai_agent_sdk::core::{
    io::{Value, bridge::policy::Fault},
    mode,
};
use serde_json::json;
use std::error::Error;

#[test]
fn replays_submission_validation() -> Result<(), Box<dyn Error>> {
    let fixtures: Vec<Value> =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/deep-mode/submission.json"))?;
    for record in fixtures {
        let input = record.get("input").unwrap_or(&Value::Null);
        let summary = input.get("summary").unwrap_or(&Value::Null);
        let evidence = input.get("evidence").unwrap_or(&Value::Null);
        let output = mode::validate_submission(&json!(input.is_object()), &mut |effect, argument| match effect {
            "summaryIsString" => Ok(json!(summary.is_string())),
            "summary" => Ok(summary.clone()),
            "evidenceIsArray" => Ok(json!(evidence.is_array())),
            "evidenceLength" => Ok(json!(evidence.as_array().map_or(0, Vec::len))),
            "evidenceItem" => Ok(argument
                .as_u64()
                .and_then(|index| usize::try_from(index).ok())
                .and_then(|index| evidence.get(index))
                .and_then(Value::as_str)
                .map_or(Value::Null, |item| json!(item))),
            _ => Err(Fault::new("Error", format!("Unexpected submission effect {effect}"))),
        });
        let actual = match output {
            Ok(_) => json!({ "input": input, "result": { "summary": summary, "evidence": evidence } }),
            Err(fault) => json!({ "input": input, "error": fault.message }),
        };
        assert_eq!(actual, record);
    }
    Ok(())
}

#[derive(Default)]
struct Progress {
    committed: bool,
    candidate: bool,
    invalidated: bool,
    calls: Vec<String>,
}

impl Progress {
    fn apply(&mut self, effect: &str, action: &str, argument: &Value) -> Result<Value, Fault> {
        match effect {
            "resetStep" => {
                self.calls.clear();
                self.candidate = false;
            }
            "dispatched" => return Ok(json!(action != "undispatched")),
            "rememberCall" => self.calls.push(action.into()),
            "isSubmission" => return Ok(json!(action == "submit_result")),
            "completionExempt" | "submissionError" | "siblingExempt" => return Ok(json!(false)),
            "hasCompletion" => return Ok(json!(self.committed)),
            "accepted" => return Ok(json!(true)),
            "resetCompletion" => {
                self.committed = false;
                self.invalidated |= argument == true;
            }
            "captureSubmission" => self.candidate = true,
            "hasCandidate" => return Ok(json!(self.candidate)),
            "stepCalls" => return Ok(json!(self.calls)),
            "commitSubmission" => {
                self.committed = true;
                self.invalidated = false;
            }
            _ => return Err(Fault::new("Error", format!("Unexpected progress effect {effect}"))),
        }
        Ok(Value::Null)
    }

    fn snapshot(&self) -> Value {
        json!({
            "completion": self.committed.then(|| json!({ "summary": "checked", "evidence": [] })),
            "invalidated": self.invalidated.then_some("tool"),
            "count": 0,
        })
    }
}

#[test]
fn replays_deep_mode_completion_state() -> Result<(), Box<dyn Error>> {
    let fixtures: Vec<Value> =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/deep-mode/progress.json"))?;
    for record in fixtures {
        let mut progress = Progress::default();
        let steps = record.get("input").and_then(Value::as_array).ok_or("missing steps")?;
        let mut snapshots = Vec::new();
        for step in steps {
            let action = step.as_str().ok_or("missing action")?;
            let kind = match action {
                "step-start" | "step-end" => action,
                _ => "tool-result",
            };
            let result = mode::progress(&json!(kind), &mut |name, value| progress.apply(name, action, &value));
            assert!(result.is_ok(), "{result:?}");
            snapshots.push(progress.snapshot());
        }
        assert_eq!(Some(&json!(snapshots)), record.get("states"));
    }
    Ok(())
}
