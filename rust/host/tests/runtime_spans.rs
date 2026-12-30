//! Public runtime scenarios for ordered, privacy-filtered model and tool spans.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, ModelRequest, Runtime, model_stream,
    runtime::{CallKind, CallSpan, ObservationEvent, ObservationPhase, RunStatus},
    tool,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::sync::{
    Notify,
    mpsc::{self, UnboundedReceiver},
};

type Test = Result<(), Box<dyn std::error::Error>>;
struct Sample {
    event: String,
    order: u64,
    phase: ObservationPhase,
    trace: String,
    parent: Option<String>,
    span: String,
    call: Option<CallSpan>,
    diagnostic: String,
}

fn observe() -> (
    impl FnMut(&ObservationEvent) -> Result<(), Error>,
    UnboundedReceiver<Sample>,
) {
    let (tx, rx) = mpsc::unbounded_channel();
    let observer = move |e: &ObservationEvent| {
        let _ = tx.send(Sample {
            event: e.event_id.clone(),
            order: e.sequence,
            phase: e.phase,
            trace: e.correlation.trace_id.clone(),
            parent: e.correlation.parent_span_id.clone(),
            span: e.correlation.span_id.clone(),
            call: e.call,
            diagnostic: format!("{e:?}"),
        });
        Err(Error::host("offline observer"))
    };
    (observer, rx)
}

async fn receive(rx: &mut UnboundedReceiver<Sample>) -> Result<Sample, Box<dyn std::error::Error>> {
    let row = tokio::time::timeout(Duration::from_secs(3), rx.recv())
        .await?
        .ok_or("missing observation")?;
    assert!(!row.diagnostic.contains("SECRET"));
    Ok(row)
}

struct Calls<'a> {
    expected: &'a [RunStatus],
    open: BTreeMap<String, u32>,
    next: u32,
}

impl Calls<'_> {
    fn check(&mut self, call: CallSpan, phase: ObservationPhase, span: String) -> Test {
        let index = usize::try_from(call.ordinal - 1)?;
        let expected_kind = if index == 0 || (index + 1 == self.expected.len() && self.expected.len() > 2) {
            CallKind::Model
        } else {
            CallKind::Tool { turn: 1, step: 1 }
        };
        assert_eq!(call.kind, expected_kind);
        if phase == ObservationPhase::Start {
            assert_eq!(call.ordinal, self.next);
            self.next += 1;
            assert_eq!(call.status, None);
            assert!(self.open.insert(span, call.ordinal).is_none());
        } else {
            assert_eq!(phase, ObservationPhase::End);
            assert_eq!(self.open.remove(&span), Some(call.ordinal));
            assert_eq!(call.status.as_ref(), self.expected.get(index));
        }
        Ok(())
    }
}

async fn verify(mut rx: UnboundedReceiver<Sample>, expected: &[RunStatus]) -> Test {
    let first = receive(&mut rx).await?;
    assert_eq!(
        (first.phase, first.order, first.call),
        (ObservationPhase::Start, 1, None)
    );
    let mut event_ids = std::collections::BTreeSet::from([first.event]);
    let mut calls = Calls {
        expected,
        open: BTreeMap::new(),
        next: 1,
    };
    for order in 2.. {
        let row = receive(&mut rx).await?;
        assert_eq!(row.order, order);
        assert_eq!(row.trace, first.trace);
        assert!(event_ids.insert(row.event));
        let Some(call) = row.call else {
            assert_eq!(row.span, first.span);
            assert_eq!(row.phase, ObservationPhase::End);
            assert!(calls.open.is_empty());
            assert_eq!(usize::try_from(calls.next - 1)?, expected.len());
            // The runtime is closed. Drain through sender drop to catch any duplicate terminal.
            assert!(tokio::time::timeout(Duration::from_secs(3), rx.recv()).await?.is_none());
            return Ok(());
        };
        assert_eq!(row.parent.as_deref(), Some(first.span.as_str()));
        assert_ne!(row.span, first.span);
        calls.check(call, row.phase, row.span)?;
    }
    Err("missing terminal".into())
}

#[tokio::test]
async fn non_streaming_call_observers_see_every_parallel_tool_and_model() -> Test {
    let (sink, rx) = observe();
    let calls = AtomicUsize::new(0);
    let runtime = Runtime::builder()
        .observer(sink)
        .observe_calls()
        .model_provider("local", move |_: ModelRequest| {
            if calls.fetch_add(1, Ordering::Relaxed) == 0 {
                model_stream([
                    Chunk::tool_call(0, "a", "work", json!({"secret":"SECRET"})),
                    Chunk::tool_call(1, "b", "work", json!({})),
                    Chunk::usage(2, 1),
                    Chunk::Finish(Finish::ToolCalls),
                ])
            } else {
                model_stream([
                    Chunk::text_start(0),
                    Chunk::text_end(0, "SECRET reply"),
                    Chunk::usage(3, 1),
                    Chunk::Finish(Finish::Stop),
                ])
            }
        })
        .build()?;
    let plugin = tool("work", "test", json!({"type":"object"}), |value: Value, _| async move {
        if value.get("secret").is_some() {
            tokio::task::yield_now().await;
            return Err(Error::tool("SECRET failure"));
        }
        Ok(json!("SECRET result"))
    })
    .parallel();
    let agent = Agent::builder("test").model("local", "m").tool(plugin).build()?;
    let mut session = runtime.session(&agent).open()?;
    assert_eq!(session.run("SECRET prompt").await?.text, "SECRET reply");
    assert_eq!(runtime.usage().tokens.total_tokens, Some(7));
    runtime.close(Duration::ZERO).await;
    verify(
        rx,
        &[
            RunStatus::Success,
            RunStatus::Error,
            RunStatus::Success,
            RunStatus::Success,
        ],
    )
    .await
}

#[tokio::test]
async fn dropping_a_run_finishes_the_tool_span_before_its_parent() -> Test {
    let (sink, rx) = observe();
    let started = Arc::new(Notify::new());
    let ready = started.clone();
    let plugin = tool("wait", "Test", json!({"type":"object"}), move |_: Value, _| {
        ready.notify_one();
        std::future::pending::<Result<Value, Error>>()
    });
    let agent = Agent::builder("test").model("local", "m").tool(plugin).build()?;
    let runtime = Runtime::builder()
        .observe_calls()
        .observer(sink)
        .model_provider("local", |_: ModelRequest| {
            model_stream([
                Chunk::tool_call(0, "id", "wait", json!({})),
                Chunk::usage(2, 1),
                Chunk::Finish(Finish::ToolCalls),
            ])
        })
        .build()?;
    let mut session = runtime.session(&agent).open()?;
    tokio::select! {
        result=session.run("SECRET")=>return Err(format!("premature settlement: {result:?}").into()),
        ()=started.notified()=>(),
        ()=tokio::time::sleep(Duration::from_secs(3))=>return Err("tool never started".into()),
    }
    assert_eq!(runtime.close(Duration::ZERO).await.active_at_close, 0);
    verify(rx, &[RunStatus::Success, RunStatus::Aborted]).await
}

#[tokio::test]
async fn empty_failover_route_ends_with_an_error() -> Test {
    let (sink, rx) = observe();
    let runtime = Runtime::builder()
        .observe_calls()
        .observer(sink)
        .model_provider("local", |_: ModelRequest| model_stream([]))
        .failover("pool", [("local", "m")])
        .build()?;
    let agent = Agent::builder("test").model("pool", "auto").build()?;
    let mut session = runtime.session(&agent).open()?;
    assert!(session.stream("SECRET").finish().await.is_err());
    runtime.close(Duration::ZERO).await;
    verify(rx, &[RunStatus::Error]).await
}

#[tokio::test]
async fn eof_without_a_finish_row_is_an_implicit_stop() -> Test {
    let (sink, rx) = observe();
    let (release, blocked) = std::sync::mpsc::channel::<()>();
    let (signal, mut seen) = mpsc::unbounded_channel();
    let runtime = Runtime::builder()
        .observe_calls()
        .observer(move |event: &ObservationEvent| {
            if event.call.is_some() && event.phase == ObservationPhase::Start {
                let _ = signal.send(());
                let _ = blocked.recv_timeout(Duration::from_secs(5));
            }
            Ok(())
        })
        .observer(sink)
        .model_provider("local", |_: ModelRequest| model_stream([Chunk::usage(2, 3)]))
        .build()?;
    let agent = Agent::builder("test").model("local", "m").build()?;
    let mut session = runtime.session(&agent).open()?;
    assert_eq!(session.run("hello").await?.usage.total_tokens, Some(5));
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(2), seen.recv()).await?,
        Some(())
    );
    runtime.close(Duration::ZERO).await;
    verify(rx, &[RunStatus::Success]).await?;
    release.send(())?;
    Ok(())
}

#[tokio::test]
async fn unwind_in_an_observer_disconnects_only_its_worker() -> Test {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let runtime = Runtime::builder()
        .observe_calls()
        .observer(move |event: &ObservationEvent| {
            if let Some(call) = event.call {
                let _ = tx.send(call);
                std::panic::resume_unwind(Box::new(()));
            }
            Ok(())
        })
        .model_provider("local", |_: ModelRequest| {
            model_stream([
                Chunk::text_end(0, "ok"),
                Chunk::usage(2, 1),
                Chunk::Finish(Finish::Stop),
            ])
        })
        .build()?;
    let agent = Agent::builder("test").model("local", "m").build()?;
    let mut session = runtime.session(&agent).open()?;
    assert_eq!(session.run("one").await?.text, "ok");
    let limit = Duration::from_secs(3);
    let opened = tokio::time::timeout(limit, rx.recv())
        .await?
        .ok_or("missing model call")?;
    assert_eq!((opened.kind, opened.status), (CallKind::Model, None));
    // Sender drop confirms the callback has unwound before the next session operation.
    assert!(tokio::time::timeout(limit, rx.recv()).await?.is_none());
    let lost = runtime.lost_observations();
    assert_eq!(session.run("two").await?.text, "ok");
    assert_eq!(runtime.lost_observations(), lost + 4);
    assert_eq!(runtime.usage().tokens.total_tokens, Some(6));
    let closed = tokio::time::timeout(limit, runtime.close(Duration::ZERO)).await?;
    assert_eq!(closed.active_at_close, 0);
    Ok(())
}
