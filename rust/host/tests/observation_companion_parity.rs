use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortSignal, HostError, bridge::sync_policy::Fault},
        observability::companion::{dispatch, send},
    },
};
use serde_json::{Value, json};
use std::{cell::RefCell, error::Error, rc::Rc};

type TestResult = Result<(), Box<dyn Error>>;

const POLICIES: [&str; 7] = [
    include_str!("../../../tests/fixtures/parity/observability-companions/policy.json"),
    include_str!("../../../tests/fixtures/parity/observability-companions/journal.json"),
    include_str!("../../../tests/fixtures/parity/observability-companions/frames.json"),
    include_str!("../../../tests/fixtures/parity/observability-companions/browser-batch.json"),
    include_str!("../../../tests/fixtures/parity/testkit/report.json"),
    include_str!("../../../tests/fixtures/parity/testkit/assertions.json"),
    include_str!("../../../tests/fixtures/parity/testkit/scripts.json"),
];

#[test]
fn replays_typescript_companion_policies() -> TestResult {
    for fixture in POLICIES {
        for row in serde_json::from_str::<Vec<Value>>(fixture)? {
            let operation = field(&row, "operation").as_str().ok_or("operation missing")?;
            let input = field(&row, "input");
            let actual = dispatch(operation, input, &mut |kind, payload| effect(input, kind, payload))?;
            let mut expected = field(&row, "expected").clone();
            if let Some(expiration) = expected.get_mut("expiresAt") {
                *expiration = json!(expiration.as_f64());
            }
            assert_eq!(actual, expected, "{operation}");
        }
    }
    Ok(())
}

fn effect(input: &Value, kind: &str, payload: Value) -> Result<Value, Fault> {
    match kind {
        "clock" => Ok(json!(42_890)),
        "render" => {
            let key = field(&payload, "key")
                .as_str()
                .ok_or_else(|| Fault::invalid("invalid content key"))?;
            let value = input.pointer("/event/data").and_then(|data| data.get(key));
            let last = field(&payload, "last") == &Value::Bool(true);
            Ok(value.filter(|value| last || !value.is_null()).map_or(
                Value::Null,
                |value| json!({ "value": value.as_str().map_or_else(|| value.to_string(), str::to_owned) }),
            ))
        }
        "url" => {
            let url = url_parts(payload.as_str().ok_or_else(|| Fault::invalid("invalid URL input"))?);
            Ok(url)
        }
        "isoDate" => Ok(json!(payload == "2026-12-04T03:00:00.000Z")),
        _ => Err(Fault::invalid(format!("unexpected effect {kind}"))),
    }
}

fn url_parts(url: &str) -> Value {
    if url == "https://example.org:8443" {
        json!({ "hostname": "example.org", "scheme": "https", "port": 8443 })
    } else {
        Value::Null
    }
}

fn field<'a>(row: &'a Value, name: &str) -> &'a Value {
    row.get(name).unwrap_or(&Value::Null)
}

#[tokio::test(flavor = "current_thread")]
async fn replays_typescript_fetch_retry_through_host() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/observability-companions/fetch.json"
    ))?;
    let batch = field(&fixture, "batch");
    let mut ack = field(&fixture, "ack").clone();
    ack.as_object_mut().ok_or("missing acknowledgment")?.remove("batchId");
    let batch_id = field(batch, "batchId").clone();
    let attempts = Rc::new(RefCell::new(0_u32));
    let delays = Rc::new(RefCell::new(Vec::new()));
    let host = TokioHost::new()?
        .with_callback("attempt", {
            let attempts = Rc::clone(&attempts);
            let batch_id = batch_id.clone();
            async move |_, _| {
                *attempts.borrow_mut() += 1;
                let reply = match *attempts.borrow() {
                    1 => json!({ "kind": "retry", "status": 429, "retryAfter": "0.025" }),
                    2 => json!({ "kind": "retry", "status": 503 }),
                    _ => json!({ "kind": "read", "body": json!({ "acceptedBatchId": batch_id }).to_string() }),
                };
                Ok(reply)
            }
        })
        .with_callback("random", async |_, _| Ok(json!(0.5)))
        .with_callback("delay", {
            let delays = Rc::clone(&delays);
            async move |value, _| {
                let delay = value
                    .as_f64()
                    .ok_or_else(|| HostError::Other("delay is not numeric".into()))?;
                delays.borrow_mut().push(delay);
                Ok(Value::Null)
            }
        });
    let actual = send(
        &host,
        &json!({
            "id": batch_id, "body": batch.to_string(), "maxAttempts": 8, "maxBatchBytes": 524288,
            "baseDelayMs": 250, "maxDelayMs": 30000
        }),
        &AbortSignal::default(),
    )
    .await?;
    assert_eq!(actual, ack);
    assert_eq!(json!(*attempts.borrow()), *field(&fixture, "count"));
    let expected_delays: Vec<f64> = serde_json::from_value(field(&fixture, "delays").clone())?;
    assert_eq!(*delays.borrow(), expected_delays);
    Ok(())
}
