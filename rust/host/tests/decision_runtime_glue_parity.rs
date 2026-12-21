use ai_agent_sdk::{
    TokioHost,
    core::{
        decision::{policy, run},
        io::{AbortSignal, HostError, Value},
    },
};
use serde_json::json;
use std::{
    cell::{Cell, RefCell},
    error::Error,
    io,
    rc::Rc,
};

#[tokio::test(flavor = "current_thread")]
async fn replays_recorded_decision_retry() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/decision/runtime-glue.json"
    ))?;
    let model = fixture.get("model").ok_or("missing model")?;
    let retry = fixture.get("retryPolicy").ok_or("missing policy")?;
    let events = Rc::new(RefCell::new(Vec::new()));
    let host = TokioHost::new()?
        .with_callback("prepare", {
            let events = Rc::clone(&events);
            let model = model.clone();
            async move |_, _| {
                events.borrow_mut().push(json!("prepare"));
                Ok(model.clone())
            }
        })
        .with_callback("evaluate", {
            let events = Rc::clone(&events);
            let attempted = Cell::new(false);
            async move |_, _| {
                events.borrow_mut().push(json!("evaluate"));
                evaluate_attempt(&attempted)
            }
        })
        .with_callback("retry", {
            let events = Rc::clone(&events);
            async move |value, _| {
                events.borrow_mut().push(retry_notice(value));
                Ok(Value::Null)
            }
        });
    let plan = evaluate_plan(model, retry);
    assert_eq!(run(&host, plan, &AbortSignal::default()).await, Ok(Value::Null));
    let recorded = fixture
        .get("events")
        .and_then(Value::as_array)
        .ok_or("missing events")?;
    let expected = recorded
        .iter()
        .filter_map(|event| match event.get("effect").and_then(Value::as_str) {
            Some("evaluate") => Some(json!("evaluate")),
            Some("retry") => Some(event.clone()),
            _ if event == "prepare" => Some(event.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(events.take(), expected);
    let questions = fixture.pointer("/input/questions").ok_or("missing questions")?;
    let result = fixture.get("returned").ok_or("missing result")?;
    policy("result", &json!([result, questions, false])).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(())
}

fn evaluate_attempt(attempted: &Cell<bool>) -> Result<Value, HostError> {
    if attempted.replace(true) {
        Ok(Value::Null)
    } else {
        Err(HostError::Callback(json!({
            "providerFailure": {"code": "RATE_LIMIT", "providerRetryAfterMs": 1}
        })))
    }
}

fn retry_notice(mut value: Value) -> Value {
    if let Some(delay) = value.get_mut("delayMs").filter(|delay| delay.as_f64() == Some(1.0)) {
        *delay = json!(1);
    }
    json!({ "effect": "retry", "value": value })
}

fn evaluate_plan(model: &Value, retry: &Value) -> Value {
    let backoff = |key| retry.get("backoff").and_then(|value| value.get(key));
    json!({
        "op": "evaluate", "provider": model.get("provider"), "model": model.get("id"), "timeoutMs": 5000,
        "policy": {
            "mode": retry.get("mode"),
            "maxRetries": retry.get("maxRetries"),
            "retryableCodes": retry.get("retryableCodes"),
            "initialDelayMs": backoff("initialDelayMs"),
            "maxDelayMs": backoff("maxDelayMs"),
            "jitterRatio": backoff("jitterRatio")
        }
    })
}
