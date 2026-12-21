use ai_agent_sdk::core::{io::bridge::policy::Fault, team::dispatch};
use serde_json::{Value, json};
use std::error::Error;

#[test]
fn replays_typescript_team_argument_validation() -> Result<(), Box<dyn Error>> {
    let fixtures: Vec<Value> =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/team/arguments.json"))?;
    for record in fixtures {
        let actual = array(field(&record, "steps"))
            .iter()
            .map(|step| match execute(step) {
                Ok(value) => json!({ "value": value }),
                Err(error) => json!({ "error": { "name": error.name, "message": error.message } }),
            })
            .collect::<Vec<_>>();
        assert_eq!(json!(actual), *field(&record, "expected"));
    }
    Ok(())
}

fn execute(step: &Value) -> Result<Value, Fault> {
    let input = field(step, "input");
    if field(step, "op") == "content" {
        let result = dispatch("teamMessageContent", field(step, "max"), &mut |effect, _| {
            Ok(match effect {
                "bytes" => json!(input.to_string().len()),
                "text" if input.is_string() => input.clone(),
                "blocks" => json!(!array(input).is_empty()),
                _ => Value::Null,
            })
        })?;
        return Ok(if result.is_null() { input.clone() } else { result });
    }
    let kind = field(step, "op").as_str().unwrap_or_default();
    let plan = json!({ "kind": if kind == "list" { "empty" } else { kind }, "label": "list_agents" });
    let targets = array(field(input, "targets"));
    let result = dispatch("teamArguments", &plan, &mut |effect, payload| {
        Ok(match effect {
            "keys" => json!(
                input
                    .as_object()
                    .into_iter()
                    .flat_map(|fields| fields.keys())
                    .collect::<Vec<_>>()
            ),
            "length" => json!(targets.len()),
            "name" => payload
                .as_u64()
                .and_then(|index| usize::try_from(index).ok())
                .and_then(|index| targets.get(index))
                .cloned()
                .unwrap_or_default(),
            "timeout" => json!(input.get("timeoutMs").is_none_or(Value::is_number)),
            key => field(input, key).clone(),
        })
    })?;
    Ok(match kind {
        "list" => input.clone(),
        "wait" if input.get("timeoutMs").is_some() => {
            json!({ "targets": result, "timeoutMs": field(input, "timeoutMs") })
        }
        "wait" => json!({ "targets": result }),
        _ => result,
    })
}

fn field<'a>(input: &'a Value, key: &str) -> &'a Value {
    input.get(key).unwrap_or(&Value::Null)
}

fn array(input: &Value) -> &[Value] {
    input.as_array().map_or(&[], Vec::as_slice)
}
