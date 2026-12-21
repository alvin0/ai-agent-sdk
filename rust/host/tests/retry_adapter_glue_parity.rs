use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortSignal, HostError, Value},
        runtime::{StreamPlan, run_stream},
    },
};
use serde_json::json;
use std::{cell::Cell, cell::RefCell, error::Error, rc::Rc};

#[tokio::test(flavor = "current_thread")]
async fn replays_prepared_retry_stream_recorded_from_typescript() -> Result<(), Box<dyn Error>> {
    let expected: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/runtime/retry-adapter-glue.json"
    ))?;
    let attempts = Rc::new(Cell::new(0));
    let opening = Rc::clone(&attempts);
    let reading = Rc::clone(&attempts);
    let observed = Rc::new(RefCell::new(Vec::new()));
    let observing = Rc::clone(&observed);
    let host = TokioHost::new()?
        .with_callback("open", async move |_, _| {
            opening.set(opening.get() + 1);
            Ok(Value::Null)
        })
        .with_callback("read", async move |_, _| {
            if reading.get() == 1 {
                Err(HostError::Callback(json!({"code":"SERVER"})))
            } else {
                Ok(json!({"kind":"chunk","id":0}))
            }
        })
        .with_callback("close", async |_, _| Ok(Value::Null))
        .with_callback("failure", async |_, _| Ok(json!({"id":0,"code":"SERVER"})))
        .with_callback("random", async |_, _| Ok(json!(0.5)))
        .with_callback("retry", async move |value, _| {
            let attempt = value.get("attempt").and_then(Value::as_f64).unwrap_or_default();
            let delay = value.get("delayMs");
            observing.borrow_mut().extend([
                json!({"nextAttemptNumber":attempt + 1.0,"delayMs":delay,"failureCode":"SERVER"}),
                json!({"provider":"route","attempt":attempt,"maxRetries":1,"code":"SERVER","delayMs":delay}),
            ]);
            Ok(Value::Null)
        });
    let events = RefCell::new(Vec::new());
    run_stream(&host, retry_plan(), &AbortSignal::default(), async |event| {
        assert_eq!(event, json!({"kind":"forward","ids":[0]}));
        events.borrow_mut().extend([
            json!({"type":"text-delta","index":0,"text":"sample"}),
            json!({"type":"finish","reason":{"kind":"stop"}}),
        ]);
        Ok(())
    })
    .await
    .map_err(|error| error.to_string())?;
    let numeric = |value: &Value, field| value.get(field).and_then(Value::as_f64);
    assert_eq!(numeric(&expected, "attempts"), Some(f64::from(attempts.get())));
    assert_eq!(expected.get("events"), Some(&json!(events.into_inner())));
    let expected_observed = expected
        .get("observed")
        .and_then(Value::as_array)
        .ok_or("missing retry observers")?;
    let observed = observed.borrow();
    assert_eq!(expected_observed.len(), observed.len());
    for (actual, expected) in observed.iter().zip(expected_observed) {
        check_observation(actual, expected);
    }
    Ok(())
}

fn retry_plan() -> StreamPlan {
    StreamPlan::Retry {
        always: false,
        has_signal: false,
        cap: 0.0,
        max_retries: 1.0,
        initial_delay_ms: 1.0,
        max_delay_ms: 10_000.0,
        jitter_ratio: 0.0,
        retryable_codes: vec!["SERVER".into()],
    }
}

fn check_observation(actual: &Value, expected: &Value) {
    for (key, value) in expected.as_object().into_iter().flatten() {
        if value.is_number() {
            assert_eq!(actual.get(key).and_then(Value::as_f64), value.as_f64());
        } else {
            assert_eq!(actual.get(key), Some(value));
        }
    }
}
