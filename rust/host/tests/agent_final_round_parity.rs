use ai_agent_sdk::{
    TokioHost,
    core::{
        agent_loop::final_round,
        io::{AbortSignal, HostError, Value},
    },
};
use serde_json::json;
use std::{cell::RefCell, error::Error, rc::Rc};

struct FinalReplay<'a> {
    scenario: &'a str,
    requests: Vec<Value>,
    errors: Vec<&'static str>,
    application_prompt: bool,
}

impl FinalReplay<'_> {
    fn effect(&mut self, effect: &str, argument: &Value) -> Result<Value, HostError> {
        let first = self.requests.len() == 2;
        let structured = self.scenario == "structured";
        match effect {
            "prompt" => {
                let producer = if structured {
                    "structured-output-finalizer"
                } else {
                    "forced-answer-empty"
                };
                assert_eq!(argument.get("producer").and_then(Value::as_str), Some(producer));
                self.application_prompt = true;
            }
            "request" => self.requests.push(json!({
                "choice": "none",
                "output": structured.then_some("json_schema"),
                "last": if self.application_prompt { "app" } else { "tool" },
            })),
            "error" => return Ok(json!(first && self.scenario == "retry error")),
            "unanswered" => return Ok(json!(first && self.scenario == "retry empty")),
            "retryBudget" | "admit" => return Ok(json!(true)),
            "retryHook" => {
                self.errors.push("TRANSPORT");
                return Ok(json!(true));
            }
            "commit" => {
                return Ok(if argument == true {
                    json!({
                        "reason": {"kind": "budget-exhausted", "budget": "steps", "forcedFinalAnswer": true},
                        "text": "42",
                    })
                } else {
                    json!({"reason": {"kind": "completed"}, "text": "{\"answer\":42}"})
                });
            }
            "usageRequired" | "usageUnavailable" | "aborted" => return Ok(json!(false)),
            "grantRetry" | "retain" | "consumeRetry" => {}
            _ => {
                return Err(HostError::Callback(
                    json!({"message": format!("Unknown final effect {effect}")}),
                ));
            }
        }
        Ok(Value::Null)
    }
}

#[tokio::test]
async fn replays_forced_and_structured_round_requests() -> Result<(), Box<dyn Error>> {
    let fixture: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/agent-continuation/final.json"
    ))?;
    for row in &fixture {
        // TokioHost callbacks are 'static, so select the recorded scenario as a named constant.
        let scenario = match row.get("scenario").and_then(Value::as_str) {
            Some("forced") => "forced",
            Some("retry error") => "retry error",
            Some("retry empty") => "retry empty",
            Some("structured") => "structured",
            _ => return Err("missing final round scenario".into()),
        };
        let structured = scenario == "structured";
        let state = Rc::new(RefCell::new(FinalReplay {
            scenario,
            requests: vec![json!({ "choice": null, "output": structured.then_some("text"), "last": "user" })],
            errors: Vec::new(),
            application_prompt: false,
        }));
        let mut host = TokioHost::new()?;
        for effect in [
            "prompt",
            "request",
            "error",
            "unanswered",
            "retryBudget",
            "admit",
            "retryHook",
            "commit",
            "usageRequired",
            "usageUnavailable",
            "aborted",
            "grantRetry",
            "retain",
            "consumeRetry",
        ] {
            let state = Rc::clone(&state);
            host = host.with_callback(effect, async move |args, _| state.borrow_mut().effect(effect, &args));
        }
        let op = if structured { "structured-final" } else { "force-final" };
        let result = final_round::run(&host, &AbortSignal::default(), op)
            .await
            .map_err(|err| err.to_string())?;
        let state = state.borrow();
        assert_eq!(Some(&result), row.get("result"));
        assert_eq!(Some(&json!(state.requests)), row.get("requests"));
        assert_eq!(Some(&json!(state.errors)), row.get("errors"));
    }
    Ok(())
}
