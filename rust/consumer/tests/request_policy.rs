//! Request hook decisions and retry-after timing through the published SDK surface.
mod common;
use ai_agent_sdk::{
    Cancel, Error, ModelRequest, RetryDecision,
    runtime::{RequestRetryHook, RetryCounts, RetryPolicy, http::retry_after},
};
use common::{QUESTION, Test, answer, helper};
use futures_util::stream;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};

fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000)
}

#[derive(Deserialize)]
struct Fixture {
    rows: Vec<Row>,
    headers: Vec<(String, Option<u64>)>,
}
#[derive(Deserialize)]
struct Row {
    input: Input,
    calls: Vec<Value>,
    decision: String,
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Input {
    always: bool,
    cap: Option<u32>,
    code: Option<String>,
    consecutive_failures: Option<u32>,
    retries: u32,
    requested: Option<u64>,
    remaining: Option<u64>,
    cancel: Option<String>,
}

fn failure(input: &Input) -> Error {
    Error::Model {
        code: input.code.clone().unwrap_or_else(|| "SERVER".into()),
        message: "down".into(),
        retry_after: input.requested.map(Duration::from_millis),
        status: None,
        retryable: false,
    }
}
fn policy(always: bool) -> RetryPolicy {
    let policy = if always {
        RetryPolicy::always()
    } else {
        RetryPolicy::normal(2)
    };
    policy.backoff(Duration::from_millis(100), Duration::from_secs(1), 0.5)
}

async fn check(row: Row) -> Test {
    let i = row.input;
    let calls = Arc::new(Mutex::new(Vec::new()));
    let record = calls.clone();
    let random = move || {
        if let Ok(mut values) = record.lock() {
            values.push(json!("random"));
        }
        0.5
    };
    let mut hook = RequestRetryHook::new(policy(i.always))?.random(random).clock(now);
    if let Some(limit) = i.cap {
        hook = hook.max_retries_per_turn(limit);
    }
    if let Some(ms) = i.remaining {
        let record = calls.clone();
        hook = hook.deadline(move || {
            if let Ok(mut values) = record.lock() {
                values.push(json!("deadline"));
            }
            now() + Duration::from_millis(ms)
        });
    }
    let record = calls.clone();
    let while_waiting = i.cancel.as_deref() == Some("waiting");
    hook = hook.wait(move |delay, signal| {
        if let Ok(mut values) = record.lock() {
            values.push(json!({"delay":delay.as_millis()}));
        }
        async move {
            if while_waiting {
                signal.cancel("waiting");
            }
        }
    });
    let cancel = Cancel::new();
    if i.cancel.as_deref() == Some("before") {
        cancel.cancel("before");
    }
    let counts = RetryCounts {
        consecutive_failures: i.consecutive_failures.unwrap_or(1),
        retries: i.retries,
    };
    let result = hook.decide(&failure(&i), counts, &cancel).await;
    assert_eq!(result == RetryDecision::Retry, row.decision == "retry");
    assert_eq!(*calls.lock().map_err(|_| "callback lock")?, row.calls);
    Ok(())
}

#[tokio::test]
async fn retries_match_request_retry_hook() -> Test {
    let fixtures: Fixture = serde_json::from_str(include_str!("request_policy.json"))?;
    assert_eq!(fixtures.rows.len(), 22);
    for row in fixtures.rows {
        check(row).await?;
    }
    for (value, delay) in fixtures.headers {
        assert_eq!(retry_after(&value, now()), delay.map(Duration::from_millis));
    }
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn retry_hook_reaches_the_session() -> Test {
    let attempts = Arc::new(Mutex::new(Vec::new()));
    let calls = attempts.clone();
    let hook = RequestRetryHook::new(policy(false))?.random(|| 0.5);
    let mut session = helper()
        .build()?
        .session()
        .model_provider("mock", move |request: ModelRequest| {
            let mut calls = calls.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            calls.push(common::request_view(request));
            let chunks = if calls.len() == 1 {
                vec![Err(failure(&Input::default()))]
            } else {
                answer().into_iter().map(Ok).collect()
            };
            stream::iter(chunks)
        })
        .on_request_error(hook.callback())
        .open()?;
    let result = session.run(QUESTION).await?;
    let requests = attempts.lock().map_err(|_| "request lock")?;
    assert_eq!(requests.len(), 2);
    assert_eq!(requests.first(), requests.last());
    assert_eq!(result.report.model_calls, 2);
    assert_eq!(result.text, "21 C");
    Ok(())
}
