use super::{Test, Waiting, agent};
use ai_agent_sdk::{
    Agent, Cancel, Chunk, Error, Finish, Limits, ModelRequest, Purpose, RetryDecision, Runtime, model_stream,
    runtime::{ObservationEvent, ObservationPhase},
    tool,
};
use serde_json::{Value, json};
use std::{
    sync::{Arc, mpsc},
    time::Duration,
};
use tokio::sync::{
    Notify,
    mpsc::{UnboundedReceiver, unbounded_channel},
};

type Sample = (String, ObservationPhase, String, Option<Value>);

async fn next(events: &mut UnboundedReceiver<Sample>) -> Result<Sample, Box<dyn std::error::Error>> {
    Ok(tokio::time::timeout(Duration::from_secs(2), events.recv())
        .await?
        .ok_or("missing event")?)
}

#[tokio::test]
async fn start_precedes_a_pending_tool_and_its_cancellation() -> Test {
    let (sender, mut receiver) = unbounded_channel();
    let runtime = Runtime::builder()
        .model_provider("local", |_: ModelRequest| {
            model_stream([
                Chunk::tool_call(0, "id", "wait", json!({})),
                Chunk::usage(2, 1),
                Chunk::Finish(Finish::ToolCalls),
            ])
        })
        .observer(move |event: &ObservationEvent| {
            let _ = sender.send((
                event.name.clone(),
                event.phase,
                event.correlation.run_id.clone(),
                event.data.get("status").cloned(),
            ));
            Ok(())
        })
        .build()?;
    let started = Arc::new(Notify::new());
    let ready = started.clone();
    let plugin = tool("wait", "test", json!({"type":"object"}), move |_: Value, _| {
        ready.notify_one();
        std::future::pending::<Result<Value, Error>>()
    });
    let definition = Agent::builder("agent").model("local", "m").tool(plugin).build()?;
    let mut session = runtime
        .session(&definition)
        .limits(Limits::default())
        .on_request_error(|_| async { RetryDecision::Fail })
        .open()?;
    let caller = Cancel::new();
    let turn = session.stream("text").with_cancel(caller.clone());
    let stop = async {
        started.notified().await;
        let start = next(&mut receiver).await?;
        assert_eq!(start.1, ObservationPhase::Start);
        assert_eq!(runtime.usage().runs, 0);
        assert_eq!(runtime.close(Duration::ZERO).await.aborted, 1);
        let end = next(&mut receiver).await?;
        assert_eq!(end.1, ObservationPhase::End);
        assert_eq!(start.2, end.2);
        assert_eq!(end.3, Some(json!("aborted")));
        Test::Ok(())
    };
    let (result, checks) =
        tokio::time::timeout(Duration::from_secs(5), async { tokio::join!(turn.finish(), stop) }).await?;
    checks?;
    assert!(matches!(result, Err(Error::Cancelled { .. })));
    assert!(caller.reason().is_none());
    assert_eq!(runtime.usage().runs, 1);
    Ok(())
}

#[tokio::test]
async fn embedding_events_straddle_the_physical_request_without_recording_the_text() -> Test {
    let (sender, mut receiver) = unbounded_channel();
    let ready = Arc::new(Notify::new());
    let started = Arc::new(Notify::new());
    let runtime = Runtime::builder()
        .embedding_provider(
            "local",
            Waiting {
                started: started.clone(),
                ready: ready.clone(),
            },
        )
        .observer(move |event: &ObservationEvent| {
            let _ = sender.send((
                event.name.clone(),
                event.phase,
                event.correlation.run_id.clone(),
                Some(Value::Object(event.data.clone())),
            ));
            Ok(())
        })
        .build()?;
    let model = runtime.embedding_model("local", "m")?;
    let receive = async {
        started.notified().await;
        let start = next(&mut receiver).await?;
        assert_eq!(start.0, "sdk.embedding.call");
        assert_eq!(start.1, ObservationPhase::Start);
        ready.notify_one();
        let end = next(&mut receiver).await?;
        assert_eq!(end.1, ObservationPhase::End);
        assert_eq!(end.2, start.2);
        assert_eq!(end.3.as_ref().and_then(|data| data.get("batchCount")), Some(&json!(1)));
        assert!(!format!("{start:?}{end:?}").contains("private text"));
        Test::Ok(())
    };
    let (value, checks) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(model.embed("private text", Purpose::RetrievalQuery), receive)
    })
    .await?;
    checks?;
    assert_eq!(value?.values, [1.0]);
    assert_eq!(runtime.usage().runs, 0);
    Ok(())
}

#[tokio::test]
async fn overflow_is_counted_without_blocking_producers() -> Test {
    let (release, wait) = mpsc::channel::<()>();
    let entered = Arc::new(Notify::new());
    let begin = entered.clone();
    let runtime = Runtime::builder()
        .model_provider("local", |_: ModelRequest| {
            model_stream([Chunk::text_end(0, "done"), Chunk::Finish(Finish::Stop)])
        })
        .observer(move |_: &ObservationEvent| {
            begin.notify_one();
            let _ = wait.recv_timeout(Duration::from_secs(10));
            Ok(())
        })
        .build()?;
    let definition = agent("test")?;
    runtime.session(&definition).open()?.run("a").await?;
    tokio::time::timeout(Duration::from_secs(2), entered.notified()).await?;
    for _ in 1..40 {
        runtime.session(&definition).open()?.run("b").await?;
    }
    assert_eq!(runtime.lost_observations(), 15);
    drop(release);
    Ok(())
}

#[tokio::test]
async fn unpolled_stream_holds_no_permit_and_cannot_start_after_close() -> Test {
    let runtime = Runtime::builder()
        .model_provider("local", |_: ModelRequest| model_stream([Chunk::Finish(Finish::Stop)]))
        .build()?;
    let mut session = runtime.session(&agent("lazy")?).open()?;
    let mut run = session.stream("later");
    let other = runtime.session(&agent("waiting")?);
    assert_eq!(runtime.close(Duration::ZERO).await.active_at_close, 0);
    assert!(other.open().is_err());
    assert!(matches!(run.next().await, Some(Err(Error::Cancelled { .. }))));
    assert_eq!(runtime.usage().runs, 0);
    Ok(())
}

#[tokio::test]
async fn caller_cancellation_only_interrupts_its_own_turn() -> Test {
    let caller = Cancel::new();
    let stop = caller.clone();
    let plugin = tool("wait", "test", json!({"type":"object"}), move |_: Value, _| {
        stop.cancel("caller stopped this turn");
        std::future::pending::<Result<Value, Error>>()
    });
    let agent = Agent::builder("test").model("local", "m").tool(plugin).build()?;
    let first = std::sync::atomic::AtomicBool::new(true);
    let runtime = Runtime::builder()
        .model_provider("local", move |_: ModelRequest| {
            if first.swap(false, std::sync::atomic::Ordering::Relaxed) {
                model_stream([
                    Chunk::tool_call(0, "id", "wait", json!({})),
                    Chunk::Finish(Finish::ToolCalls),
                ])
            } else {
                model_stream([Chunk::text_end(0, "again"), Chunk::Finish(Finish::Stop)])
            }
        })
        .build()?;
    let mut session = runtime.session(&agent).open()?;
    let turn = session.stream("first").with_cancel(caller);
    let result = tokio::time::timeout(Duration::from_secs(2), turn.finish()).await?;
    assert!(matches!(result, Err(Error::Cancelled { reason }) if reason == "caller stopped this turn"));
    assert_eq!(session.run("second").await?.text, "again");
    assert_eq!(runtime.usage().runs, 2);
    assert_eq!(runtime.close(Duration::ZERO).await.active_at_close, 0);
    Ok(())
}
