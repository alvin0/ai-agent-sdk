use ai_agent_sdk::core::{io::bridge::policy::Fault, leaf::dispatch};
use serde_json::{Value, json};
use std::io;

#[test]
fn replays_typescript_integration_evidence() -> Result<(), Box<dyn std::error::Error>> {
    let cases: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/companion-integration/operations.json"
    ))?;
    for case in cases {
        replay(&case)?;
    }
    Ok(())
}

fn replay(case: &Value) -> Result<(), Box<dyn std::error::Error>> {
    let mut logs = Vec::new();
    let mut ids = 0;
    let mut time = 0;
    let mut marks = 0;
    let mut effect = |kind: &str, payload: Value| match kind {
        "randomId" => {
            ids += 1;
            Ok(json!(format!("recorded-{ids}")))
        }
        "clock" => {
            time += 4;
            Ok(json!(time))
        }
        "log" => {
            logs.push(payload);
            Ok(Value::Null)
        }
        "markTerminal" => {
            marks += 1;
            Ok(Value::Null)
        }
        _ => Err(Fault::new("Error", format!("Unexpected fixture effect: {kind}"))),
    };
    let operation = dispatch("integrationStart", case, &mut effect)?;
    let base = operation.get("base");
    let invalid = dispatch("integrationAttempt", &json!({"base": base, "number": 0}), &mut effect)
        .err()
        .ok_or_else(|| io::Error::other("accepted an invalid attempt number"))?;
    assert_eq!(Some(&serde_json::to_value(invalid)?), case.get("invalid"));
    let attempt = dispatch("integrationAttempt", &json!({"base": base, "number": 1}), &mut effect)?;
    for state in [&attempt, &operation] {
        let mut input = json!({"profile": case.get("profile"), "state": state, "status": case.get("status")});
        if case.get("status").and_then(Value::as_str) == Some("error")
            && let (Some(input), Some(code)) = (input.as_object_mut(), case.get("code"))
        {
            input.insert("code".into(), code.clone());
        }
        dispatch("integrationFinish", &input, &mut effect)?;
        dispatch("integrationFinish", &json!({"terminal": true}), &mut effect)?;
    }
    assert_eq!(marks, 2);
    assert_eq!(Value::Array(logs), expected_records(case));

    let codes = case
        .get("errorCodes")
        .and_then(Value::as_array)
        .ok_or_else(|| io::Error::other("missing error codes"))?;
    for pair in codes {
        let result = dispatch("integrationCode", case, &mut |kind, field| {
            if kind == "errorField" && field == "code" {
                Ok(pair.get(0).cloned().unwrap_or_default())
            } else {
                Ok(Value::Null)
            }
        })?;
        assert_eq!(Some(&result), pair.get(1));
    }
    Ok(())
}

fn expected_records(case: &Value) -> Value {
    let mut records = case.get("records").cloned().unwrap_or_default();
    for row in records.as_array_mut().into_iter().flatten() {
        if let Some(duration) = row.pointer_mut("/fields/durationMs")
            && let Some(value) = duration.as_f64()
        {
            // JavaScript has one number type. Rust logs monotonic durations as f64.
            *duration = json!(value);
        }
    }
    records
}
