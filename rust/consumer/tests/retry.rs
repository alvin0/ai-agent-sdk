//! A new request is a separate model call. Provider attempts are internal to a model.
mod common;
use ai_agent_sdk::{Cancel, Chunk, Error, Event, ModelRequest, RequestError, RetryDecision};
use common::{QUESTION, Test, answer, helper, request_view};
use futures_util::stream;
use serde_json::{Value, json};
use std::{
    future::pending,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::Duration,
};
use tokio::time::{sleep, timeout};

fn failed() -> Error {
    Error::Model {
        code: "SERVER".into(),
        message: "bad".into(),
        status: Some(503),
        retry_after: Some(Duration::from_millis(80)),
        retryable: true,
    }
}

async fn decide(context: RequestError) -> RetryDecision {
    assert_eq!(context.failure, failed());
    assert_eq!((context.retries, context.consecutive_failures), (0, 1));
    assert!(context.cancel.reason().is_none());
    if let Error::Model {
        retry_after: Some(delay),
        ..
    } = context.failure
    {
        sleep(delay).await;
        return RetryDecision::Retry;
    }
    RetryDecision::Fail
}

#[tokio::test(start_paused = true)]
async fn retry_preserves_usage_and_resumes_an_interrupted_wait() -> Test {
    let expected: Value = serde_json::from_slice(include_bytes!("parity.json"))?;
    let (send, requests) = mpsc::channel();
    let calls = AtomicUsize::default();
    let model = move |request: ModelRequest| {
        assert!(send.send(request_view(request)).is_ok());
        let chunks = match calls.fetch_add(1, Ordering::Relaxed) {
            0 => vec![Ok(Chunk::usage(2, 1)), Err(failed())],
            _ => answer().into_iter().map(Ok).collect(),
        };
        stream::iter(chunks)
    };
    let mut session = helper()
        .build()?
        .session()
        .model_provider("mock", model)
        .on_request_error(decide)
        .open()?;
    let mut run = session.stream(QUESTION);
    let mut events = Vec::new();
    while let Ok(Some(event)) = timeout(Duration::from_millis(50), run.next()).await {
        events.push(event?.kind());
    }
    while let Some(event) = timeout(Duration::from_millis(40), run.next()).await? {
        events.push(event?.kind());
    }
    let reply = run.finish().await?;
    let observed = json!({
        "events":events, "requests":requests.try_iter().collect::<Vec<_>>(),
        "executions":[], "reason":{"kind":reply.reason.kind()}, "text":reply.text,
        "usage":reply.usage,"steps":reply.steps,"toolCalls":reply.tool_calls,
        "modelCalls":reply.report.model_calls,
    });
    assert_eq!(Some(&observed), expected.get("retry"));
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn cancel_pending_decision_and_reuse() -> Test {
    let signal = Cancel::new();
    let calls = Arc::new(AtomicUsize::default());
    let counter = calls.clone();
    let mut session = helper()
        .build()?
        .session()
        .model_provider("mock", move |_: ModelRequest| {
            let chunks = match counter.fetch_add(1, Ordering::Relaxed) {
                0 => vec![Err(failed())],
                _ => answer().into_iter().map(Ok).collect(),
            };
            stream::iter(chunks)
        })
        .on_request_error(|_| pending())
        .open()?;
    let mut run = session.stream(QUESTION).with_cancel(signal.clone());
    while let Ok(Some(event)) = timeout(Duration::from_millis(1), run.next()).await {
        assert!(!matches!(event?, Event::AgentEnd));
    }
    signal.cancel("stop");
    assert!(matches!(run.finish().await, Err(Error::Cancelled { reason }) if reason == "stop"));
    assert_eq!(session.run("Again").await?.text, "21 C");
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    Ok(())
}

#[tokio::test]
async fn decline_keeps_failure() -> Test {
    let mut session = helper()
        .build()?
        .session()
        .model_provider("mock", |_: ModelRequest| stream::iter([Err(failed())]))
        .on_request_error(|_| async { RetryDecision::Fail })
        .open()?;
    assert!(matches!(session.run(QUESTION).await, Err(error) if error == failed()));
    assert_eq!(session.last_report().map(|r| r.model_calls), Some(1));
    Ok(())
}
