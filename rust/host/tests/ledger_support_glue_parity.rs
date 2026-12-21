use ai_agent_sdk::core::{agent_policy, io::bridge::policy::Fault};
use serde::Deserialize;
use serde_json::{Value, json};
use std::error::Error;

#[derive(Deserialize)]
struct Recording {
    operation: String,
    input: Value,
    value: Option<Value>,
    error: Option<Value>,
}

#[test]
fn replays_typescript_ledger_support_policies() -> Result<(), Box<dyn Error>> {
    let rows: Vec<Recording> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/accounting/ledger-support-glue.json"
    ))?;
    let mut tracker = json!({"accepted":0,"rejected":0,"pending":0,"reached":"none"});
    let mut failure = None;
    for row in rows {
        let outcome = match row.operation.as_str() {
            "limits" => capture("ledgerLimits", &row.input),
            "usagePolicy" => capture("ledgerUsagePolicy", &row.input),
            "receipt" | "merge" => update(&row, &mut tracker, &mut failure),
            "summary" => summary(&row.input, &tracker, failure.as_ref()),
            _ => continue,
        };
        match (outcome, row.value, row.error) {
            (Ok(actual), Some(expected), None) => check_output(&row.operation, &actual, &expected)?,
            (Err(actual), None, Some(expected)) => {
                assert_eq!(expected.get("name"), Some(&json!(actual.name)));
                assert_eq!(expected.get("message"), Some(&json!(actual.message)));
            }
            (actual, value, error) => return Err(format!("{actual:?} did not match {value:?} {error:?}").into()),
        }
    }
    Ok(())
}

fn check_output(operation: &str, actual: &Value, expected: &Value) -> Result<(), Box<dyn Error>> {
    let actual = actual.as_object().ok_or("ledger output must be an object")?;
    let expected = expected.as_object().ok_or("recorded ledger output must be an object")?;
    assert_eq!(actual.len(), expected.len(), "{operation}");
    for (key, expected) in expected {
        let value = actual.get(key).ok_or("missing ledger output field")?;
        if let Some(expected) = expected.as_f64() {
            assert_eq!(value.as_f64(), Some(expected), "{operation}.{key}");
        } else {
            assert_eq!(value, expected, "{operation}.{key}");
        }
    }
    Ok(())
}

fn capture(operation: &str, input: &Value) -> Result<Value, Fault> {
    agent_policy::dispatch(operation, &Value::Null, &mut |effect, _| {
        let value = if effect == "estimatorId" {
            input.get("estimator").and_then(|value| value.get("id"))
        } else {
            input.get(effect)
        };
        Ok(value.cloned().unwrap_or(Value::Null))
    })
}

fn update(row: &Recording, tracker: &mut Value, failure: &mut Option<Value>) -> Result<Value, Fault> {
    let operation = if row.operation == "receipt" {
        "ledgerReceipt"
    } else {
        "ledgerDeliveryMerge"
    };
    *tracker = agent_policy::dispatch(
        operation,
        &json!({ "tracker": tracker, "next": row.input }),
        &mut |_, _| Ok(Value::Null),
    )?;
    if let Some(error) = row.input.get("lastFailure") {
        *failure = Some(error.clone());
    }
    Ok(with_failure(tracker.clone(), failure.as_ref()))
}

fn summary(input: &Value, tracker: &Value, failure: Option<&Value>) -> Result<Value, Fault> {
    agent_policy::dispatch(
        "ledgerDeliverySummary",
        &json!({ "mode": input, "tracker": tracker }),
        &mut |_, _| Ok(Value::Null),
    )
    .map(|value| with_failure(value, failure))
}

fn with_failure(mut value: Value, failure: Option<&Value>) -> Value {
    if let (Some(output), Some(error)) = (value.as_object_mut(), failure) {
        output.insert("lastFailure".into(), error.clone());
    }
    value
}
