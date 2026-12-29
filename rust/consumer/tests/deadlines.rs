//! Check cancellation before, during and after the host suspension.
use ai_agent_sdk::{Agent, Cancel, Chunk, Error, Finish, Limits, ModelRequest, model_stream, tool};
use futures_util::{StreamExt, stream};
use serde_json::{Value, json};
use std::{
    error,
    future::pending,
    sync::Arc,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tokio::time::timeout;

type Test = Result<(), Box<dyn error::Error>>;

fn helper() -> ai_agent_sdk::AgentBuilder {
    Agent::builder("helper").model("mock", "m-1").instructions("Be short.")
}

#[tokio::test(start_paused = true)]
async fn run_deadline_interrupts_pending_model() -> Test {
    let mut session = helper()
        .build()?
        .session()
        .limits(Limits {
            timeout: Some(Duration::from_millis(12)),
            ..Limits::default()
        })
        .model_provider("mock", |_| stream::pending())
        .open()?;
    let result = timeout(Duration::from_secs(2), session.run("hi")).await?;
    assert!(matches!(result, Err(Error::Limit {code, ..}) if code == "RUN_TIMEOUT"));
    assert_eq!(session.last_report().map(|r| r.model_calls), Some(1));
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn idle_deadline_after_a_chunk() -> Test {
    let mut session = helper()
        .build()?
        .session()
        .limits(Limits {
            model_idle: Some(Duration::from_millis(12)),
            ..Limits::default()
        })
        .model_provider("mock", |_| {
            model_stream([Chunk::text_start(0)]).chain(stream::pending())
        })
        .open()?;
    let result = timeout(Duration::from_secs(2), session.run("hi")).await?;
    assert!(matches!(result, Err(Error::Model {code, message, ..})
        if code == "MODEL_TIMEOUT" && message == "model stream sent no data for 12ms"));
    Ok(())
}

#[tokio::test]
async fn external_token_wakes_a_pending_read() -> Test {
    let signal = Cancel::new();
    let cancel = signal.clone();
    let (sent, mut waiting) = tokio::sync::mpsc::unbounded_channel();
    let mut session = helper()
        .build()?
        .session()
        .model_provider("mock", move |req: ModelRequest| {
            assert!(sent.send(req.cancel).is_ok());
            stream::once(pending())
        })
        .open()?;
    let task = tokio::spawn(async move { session.run_with_cancel("hi", signal).await });
    let child = waiting.recv().await.ok_or("no model call")?;
    cancel.cancel("first");
    cancel.cancel("ignored");
    let result = timeout(Duration::from_secs(2), task).await??;
    assert!(matches!(result, Err(Error::Cancelled {reason}) if reason == "first"));
    assert_eq!(child.reason(), Some("first"));
    Ok(())
}

#[tokio::test]
async fn stop_before_body_and_after_answer() -> Test {
    let started = Arc::new(AtomicBool::new(false));
    let flag = started.clone();
    let t = tool("t", "t", json!({"type":"object"}), move |_: Value, _| {
        flag.store(true, Ordering::SeqCst);
        async { Ok(json!({})) }
    });
    let mut session = helper()
        .tool(t)
        .build()?
        .session()
        .model_provider("mock", |_| {
            model_stream([
                Chunk::tool_call(0, "a", "t", json!({})),
                Chunk::Finish(Finish::ToolCalls),
            ])
        })
        .open()?;
    let signal = Cancel::new();
    let mut reader = session.stream("hi").with_cancel(signal.clone());
    while let Some(Ok(event)) = reader.next().await {
        if event.kind() == "tool-call" {
            signal.cancel("enough");
        }
    }
    assert!(matches!(reader.finish().await, Err(Error::Cancelled { .. })));
    assert!(!started.load(Ordering::SeqCst));
    let mut session = helper()
        .build()?
        .session()
        .model_provider("mock", |_| {
            model_stream([Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)])
        })
        .open()?;
    let late = Cancel::new();
    let reply = session.run_with_cancel("hi", late.clone()).await?;
    late.cancel("late");
    assert_eq!(reply.text, "ok");
    assert_eq!(session.run("hi").await?.text, "ok");
    Ok(())
}

#[tokio::test]
async fn dispatch_error_preserves_retry_metadata() -> Test {
    let failure = Error::Model {
        code: "BUSY".into(),
        message: "wait".into(),
        status: Some(429),
        retryable: true,
        retry_after: Some(Duration::from_millis(500)),
    };
    let error = failure.clone();
    let mut session = helper()
        .build()?
        .session()
        .model_provider("mock", move |_| stream::iter([Err(error.clone())]))
        .open()?;
    assert_eq!(session.run("hi").await.err(), Some(failure));
    assert_eq!(session.last_report().map(|r| r.steps), Some(1));
    Ok(())
}
