use ai_agent_sdk::{
    TokioHost,
    core::{
        embedding::task::{RetryInput, run_retry},
        io::{AbortSignal, HostError, Value},
    },
};
use serde::Deserialize;
use serde_json::json;
use std::{cell::RefCell, error::Error, io, rc::Rc};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Fixture {
    name: String,
    code: String,
    retry_after: Option<f64>,
    options: Options,
    delays: Vec<f64>,
    attempts: usize,
    records: Vec<Value>,
    phase: String,
    retryable: Option<bool>,
    dispatch: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Options {
    max_retries: u32,
    backoff: Value,
}

#[derive(Deserialize)]
struct Outcome {
    phase: String,
    retryable: Option<bool>,
    dispatch: Option<String>,
    records: Vec<Value>,
}

async fn replay(fixture: Fixture) -> Result<(), Box<dyn Error>> {
    let retryable_codes = ["SERVER", "RATE_LIMIT"];
    let mut policy = fixture
        .options
        .backoff
        .as_object()
        .cloned()
        .ok_or_else(|| io::Error::other("missing backoff fixture"))?;
    policy.insert("mode".into(), json!("normal"));
    policy.insert("maxRetries".into(), json!(fixture.options.max_retries));
    policy.insert("retryableCodes".into(), json!(retryable_codes));
    let input: RetryInput = serde_json::from_value(json!({
        "policy": policy, "customSleep": true, "separateRequestSignal": false, "succeeded": false,
    }))?;
    let delays = Rc::new(RefCell::new(Vec::new()));
    let sleep_delays = Rc::clone(&delays);
    let first = json!({ "failureCode": fixture.code, "retryAfter": fixture.retry_after, "dispatch": "unknown" });
    let host = TokioHost::new()?
        .with_callback("attempt", async move |attempt, _| {
            if attempt.as_u64() == Some(1) {
                return Err(HostError::Callback(first.clone()));
            }
            Ok(json!("sent"))
        })
        .with_callback("random", async |_, _| Ok(json!(0.25)))
        .with_callback("retry", async |_, _| Ok(Value::Null))
        .with_callback("sleep", async move |delay, _| {
            let delay = delay
                .as_f64()
                .ok_or_else(|| HostError::Other("missing sleep delay".into()))?;
            sleep_delays.borrow_mut().push(delay);
            Ok(json!(true))
        });
    let outcome = run_retry(&host, input, &AbortSignal::default())
        .await
        .map_err(|error| io::Error::other(error.to_string()))?;
    let outcome: Outcome = serde_json::from_value(outcome)?;
    assert_eq!(outcome.phase, fixture.phase, "{}", fixture.name);
    assert_eq!(outcome.retryable, fixture.retryable, "{}", fixture.name);
    assert_eq!(outcome.dispatch, fixture.dispatch, "{}", fixture.name);
    assert_eq!(outcome.records, fixture.records, "{}", fixture.name);
    assert_eq!(outcome.records.len(), fixture.attempts, "{}", fixture.name);
    assert_eq!(*delays.borrow(), fixture.delays, "{}", fixture.name);
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn replays_legacy_typescript_embedding_retries() -> Result<(), Box<dyn Error>> {
    let fixtures: Vec<Fixture> =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/embedding/retry.json"))?;
    for fixture in fixtures {
        replay(fixture).await?;
    }
    Ok(())
}
