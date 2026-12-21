use ai_agent_sdk::core::{accounting::delivery, io::bridge::policy::Fault};
use serde_json::{Value, json};
use std::error::Error;

#[test]
fn replays_typescript_ledger_receipts_and_usage_defaults() -> Result<(), Box<dyn Error>> {
    let record: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/accounting/delivery.json"))?;
    policies(&record)?;
    receipts(&record)
}

fn policies(record: &Value) -> Result<(), Box<dyn Error>> {
    let rows = field(record, "cases").as_array().ok_or("cases")?;
    let expected = field(record, "policies").as_array().ok_or("policies")?;
    for (input, expected) in rows.iter().zip(expected) {
        let estimator = field(input, "estimator");
        let policy = delivery::dispatch("ledgerUsagePolicy", &Value::Null, &mut |effect, _| match effect {
            "onMissing" | "estimateTimeoutMs" => Ok(field(input, effect).clone()),
            "estimatorId" => Ok(field(estimator, "id").clone()),
            "estimatorPresent" => Ok(json!(!estimator.is_null())),
            _ => Err(Fault::new("Error", format!("Unexpected effect {effect}"))),
        });
        match policy {
            Ok(config) => {
                let expected = field(expected, "value");
                assert_eq!(field(&config, "onMissing"), field(expected, "onMissing"));
                assert_eq!(
                    number(&config, "estimateTimeoutMs"),
                    number(expected, "estimateTimeoutMs")
                );
            }
            Err(error) => assert_eq!(
                json!({"name":error.name,"message":error.message}),
                *field(expected, "error")
            ),
        }
    }
    Ok(())
}

fn receipts(record: &Value) -> Result<(), Box<dyn Error>> {
    let rows = field(record, "operations").as_array().ok_or("operations")?;
    let expected = field(record, "delivery").as_array().ok_or("delivery")?;
    let mut tracker = json!({"accepted":0,"rejected":0,"pending":0,"reached":"none"});
    for (row, expected) in rows.iter().zip(expected) {
        let op = if row.get(0).and_then(Value::as_str) == Some("receipt") {
            "ledgerReceipt"
        } else {
            "ledgerDeliveryMerge"
        };
        tracker = run(op, &json!({"tracker":tracker,"next":row.get(1)}))?;
        let summary = run("ledgerDeliverySummary", &json!({"tracker":tracker,"mode":"audit"}))?;
        for key in ["mode", "requiredBoundary", "reachedBoundary", "complete"] {
            assert_eq!(field(&summary, key), field(expected, key));
        }
        for key in ["acceptedCritical", "rejectedCritical", "pendingCritical"] {
            assert_eq!(number(&summary, key), number(expected, key));
        }
    }
    Ok(())
}

fn run(op: &str, input: &Value) -> Result<Value, Box<dyn Error>> {
    delivery::dispatch(op, input, &mut |effect, _| {
        Err(Fault::new("Error", format!("Unexpected effect {effect}")))
    })
    .map_err(|fault| fault.message.into())
}

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

fn number(value: &Value, key: &str) -> Option<f64> {
    field(value, key).as_f64()
}
