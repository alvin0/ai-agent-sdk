use ai_agent_sdk::core::{
    agent_policy::dispatch,
    io::{Value, bridge::policy::Fault},
};
use serde_json::json;
use std::error::Error;

type TestResult = Result<(), Box<dyn Error>>;

fn fixture() -> Result<Value, serde_json::Error> {
    serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/agent-continuation/controls.json"
    ))
}

fn value<'a>(input: &'a Value, key: &str) -> &'a Value {
    input.get(key).unwrap_or(&Value::Null)
}

fn policy_error(fault: Fault) -> Box<dyn Error> {
    fault.message.into()
}

fn unexpected(name: &str, _: Value) -> Result<Value, Fault> {
    Err(Fault::new("Error", format!("Unexpected effect {name}")))
}

#[test]
fn replays_control_text_and_worker_configuration() -> TestResult {
    let fixture = fixture()?;
    let text = value(&fixture, "text");
    for name in [
        "accept",
        "acceptWithDraft",
        "orphan",
        "check",
        "checkInput",
        "checkTool",
    ] {
        assert_eq!(
            dispatch("modeControlText", &json!(name), &mut unexpected).map_err(policy_error)?,
            *value(text, name)
        );
    }
    assert_eq!(
        dispatch("modeUserInputSchema", &Value::Null, &mut unexpected).map_err(policy_error)?,
        *value(text, "userInputSchema")
    );
    for (name, input) in [
        ("worker", json!({"name": "fixture"})),
        (
            "workerRole",
            json!({"name": "fixture", "role": "reader", "instructions": "Read only"}),
        ),
    ] {
        assert_eq!(
            dispatch("teamWorkerPrompt", &input, &mut unexpected).map_err(policy_error)?,
            *value(text, name)
        );
    }
    for row in value(&fixture, "depth").as_array().ok_or("missing depth rows")? {
        let actual = dispatch("teamWorkerDepth", value(row, "input"), &mut unexpected);
        if let Some(message) = row.get("error") {
            assert_eq!(json!(actual.err().ok_or("expected depth failure")?.message), *message);
        } else {
            assert_eq!(actual.map_err(policy_error)?, *value(row, "result"));
        }
    }
    Ok(())
}

#[test]
fn replays_team_validation() -> TestResult {
    let fixture = fixture()?;
    for row in value(&fixture, "team").as_array().ok_or("missing team rows")? {
        let kind = value(row, "kind");
        let input = value(row, "input");
        let local = value(row, "local") == true;
        let label = match (kind.as_str(), local) {
            (Some("name"), true) => "managed agent name",
            (Some("name"), false) => "A2A member name",
            _ => "fixture",
        };
        let fact = if kind == "object" {
            json!(input.is_object())
        } else {
            input.clone()
        };
        let arguments =
            json!({"kind": kind, "value": fact, "label": label, "local": local, "limit": value(row, "limit")});
        let actual = dispatch("teamValidate", &arguments, &mut unexpected);
        if let Some(message) = row.get("error") {
            assert_eq!(
                json!(actual.err().ok_or("expected validation failure")?.message),
                *message
            );
        } else {
            let result = actual.map_err(policy_error)?;
            assert_eq!(if result.is_null() { input } else { &result }, value(row, "result"));
        }
    }
    Ok(())
}

struct InputHost {
    objects: Vec<Value>,
}

impl InputHost {
    fn describe(&mut self, value: Value) -> Value {
        if let Some(text) = value.as_str() {
            return json!(["string", null, text]);
        }
        let index = self.objects.len();
        let description = match &value {
            Value::Array(items) => json!(["array", index, items.len()]),
            Value::Object(_) => json!(["object", index]),
            _ => return json!(["other"]),
        };
        self.objects.push(value);
        description
    }

    fn effect(&mut self, name: &str, args: &Value, input: &Value) -> Result<Value, Fault> {
        if name == "root" {
            return Ok(self.describe(input.clone()));
        }
        let object = args
            .get(0)
            .and_then(Value::as_u64)
            .and_then(|id| usize::try_from(id).ok())
            .and_then(|id| self.objects.get(id));
        let value = match name {
            "field" => object.and_then(|object| object.get(args.get(1)?.as_str()?)),
            "item" => object.and_then(|object| object.get(usize::try_from(args.get(1)?.as_u64()?).ok()?)),
            _ => return unexpected(name, args.clone()),
        };
        Ok(self.describe(value.cloned().unwrap_or_default()))
    }
}

#[test]
fn replays_user_input_parsing() -> TestResult {
    let fixture = fixture()?;
    for row in value(&fixture, "input").as_array().ok_or("missing user input rows")? {
        let mut host = InputHost { objects: Vec::new() };
        let mut effect = |name: &str, args| host.effect(name, &args, value(row, "input"));
        let actual = dispatch("modeParseUserInput", &Value::Null, &mut effect);
        if let Some(message) = row.get("error") {
            assert_eq!(json!(actual.err().ok_or("expected input failure")?.message), *message);
        } else {
            assert_eq!(actual.map_err(policy_error)?, *value(row, "result"));
        }
    }
    Ok(())
}
