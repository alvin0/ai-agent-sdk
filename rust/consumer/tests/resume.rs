//! Dropping a read suspends a reader. Dropping the invocation retires it.
use ai_agent_sdk::{
    Agent, Chunk, EndReason, Error, Finish, Limits, Model, ModelRequest, ModelStream, Role, Session, ToolContext,
    Usage, model_stream, tool,
};
use futures_util::{StreamExt, stream};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    future::pending,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::{
    sync::{Mutex, Notify},
    time::timeout,
};

type Test = Result<(), Box<dyn std::error::Error>>;

fn helper() -> ai_agent_sdk::AgentBuilder {
    Agent::builder("helper").model("mock", "m-1").instructions("Be short.")
}

#[derive(Default)]
struct State {
    requests: AtomicUsize,
    bodies: AtomicUsize,
    gate: Notify,
}

struct Delayed(Arc<State>, u32);

impl Model for Delayed {
    fn stream(&self, request: ModelRequest) -> ModelStream {
        self.0.requests.fetch_add(1, Ordering::SeqCst);
        let first = !request.messages.iter().any(|m| m.role() == Role::Assistant);
        if first && self.1 > 0 {
            let calls = (0..self.1).map(|i| Chunk::tool_call(i, i.to_string(), "read", json!({})));
            return ModelStream::new(stream::iter(
                calls
                    .chain([Chunk::usage(5, 2), Chunk::Finish(Finish::ToolCalls)])
                    .map(Ok),
            ));
        }
        let state = self.0.clone();
        let begin = stream::once(async move {
            if first {
                state.gate.notified().await;
            }
            Ok(Chunk::text_start(0))
        });
        ModelStream::new(begin.chain(model_stream([
            Chunk::delta(0, "done"),
            Chunk::text_end(0, "done"),
            Chunk::Usage(Usage::new(5, 2)),
            Chunk::Finish(Finish::Stop),
        ])))
    }
}

#[derive(Serialize)]
struct Record {
    key: String,
}

fn open(state: Arc<State>, count: u32) -> Result<Session, Error> {
    let model = Delayed(state.clone(), count);
    let read = tool(
        "read",
        "read",
        json!({"type":"object"}),
        move |_: Value, ctx: ToolContext| {
            let state = state.clone();
            async move {
                state.bodies.fetch_add(1, Ordering::SeqCst);
                state.gate.notified().await;
                Ok(Record { key: ctx.call_id })
            }
        },
    );
    let agent = helper().tool(if count > 1 { read.parallel() } else { read }).build()?;
    agent.session().model_provider("mock", model).open()
}

async fn interrupt_read(count: u32) -> Test {
    let state = Arc::new(State::default());
    let mut session = open(state.clone(), count)?;
    let mut reader = session.stream("hello");
    let mut events = Vec::new();
    let tick = Duration::from_millis(4);
    while let Ok(Some(event)) = timeout(tick, reader.next()).await {
        events.push(event?.kind());
    }
    assert!(timeout(tick, reader.next()).await.is_err());
    assert_eq!(state.requests.load(Ordering::SeqCst), 1);
    assert_eq!(state.bodies.load(Ordering::SeqCst), usize::try_from(count)?);
    state.gate.notify_waiters();
    while let Some(event) = timeout(Duration::from_secs(2), reader.next()).await? {
        events.push(event?.kind());
    }
    let reply = reader.finish().await?;
    check_result(&state, count, reply, &events)
}

fn check_result(state: &State, count: u32, reply: ai_agent_sdk::Response, events: &[&str]) -> Test {
    assert_eq!(reply.text, "done");
    assert_eq!(reply.reason, EndReason::Completed);
    assert_eq!(reply.tool_calls, count);
    assert_eq!(reply.usage.total_tokens, Some(if count == 0 { 7 } else { 14 }));
    assert_eq!(state.requests.load(Ordering::SeqCst), if count == 0 { 1 } else { 2 });
    assert_eq!(state.bodies.load(Ordering::SeqCst), usize::try_from(count)?);
    assert_eq!(
        events.iter().filter(|name| **name == "tool-result").count(),
        usize::try_from(count)?
    );
    assert_eq!(events.last(), Some(&"agent-end"));
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn cancel_read_during_model() -> Test {
    interrupt_read(0).await
}

#[tokio::test(start_paused = true)]
async fn cancel_read_during_exclusive_tool() -> Test {
    interrupt_read(1).await
}

#[tokio::test(start_paused = true)]
async fn cancel_read_during_parallel_tools() -> Test {
    interrupt_read(2).await
}

#[tokio::test(start_paused = true)]
async fn default_model_idle_is_ten_minutes() -> Test {
    let mut session = helper()
        .build()?
        .session()
        .model_provider("mock", |_| stream::pending())
        .open()?;
    let start = tokio::time::Instant::now();
    let result = timeout(Duration::from_secs(601), session.run("hello")).await?;
    assert!(matches!(result,Err(Error::Model {code, message,..})
        if code=="MODEL_TIMEOUT" && message=="model stream sent no data for 600000ms"));
    assert_eq!(start.elapsed(), Duration::from_secs(600));
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn run_deadline_stops_tool() -> Test {
    let forever = tool("read", "read", json!({"type":"object"}), |_: Value, _| {
        pending::<Result<Record, Error>>()
    });
    let state = Arc::new(State::default());
    let mut session = helper()
        .tool(forever)
        .build()?
        .session()
        .limits(Limits {
            timeout: Some(Duration::from_millis(50)),
            ..Limits::default()
        })
        .model_provider("mock", Delayed(state.clone(), 1))
        .open()?;
    let result = timeout(Duration::from_secs(1), session.run("hello")).await?;
    assert!(matches!(result, Err(Error::Limit {code,..}) if code=="RUN_TIMEOUT"));
    assert_eq!(state.requests.load(Ordering::SeqCst), 1);
    assert_eq!(session.last_report().map(|r| r.usage.total_tokens), Some(Some(7)));
    Ok(())
}

async fn unwinding(tool_panic: bool) -> Test {
    let fail = tool::<Value, _, _, Record>("read", "read", json!({"type":"object"}), |_: Value, _| async {
        std::panic::resume_unwind(Box::new("tool failed"))
    });
    let sent = AtomicUsize::default();
    let session = helper()
        .tool(fail)
        .build()?
        .session()
        .model_provider("mock", move |_| {
            let chunk = match sent.fetch_add(1, Ordering::SeqCst) {
                0 if tool_panic => Chunk::tool_call(0, "a", "read", json!({})),
                0 => std::panic::resume_unwind(Box::new("provider failed")),
                _ => Chunk::text_end(0, "ok"),
            };
            let reason = if matches!(chunk, Chunk::ToolCall { .. }) {
                Finish::ToolCalls
            } else {
                Finish::Stop
            };
            model_stream([chunk, Chunk::Finish(reason)])
        })
        .open()?;
    let session = Arc::new(Mutex::new(session));
    let active = session.clone();
    let task = tokio::spawn(async move { active.lock().await.run("hi").await });
    assert!(matches!(task.await,Err(e) if e.is_panic()));
    let mut session = session.lock().await;
    assert!(session.last_report().is_some());
    assert_eq!(session.run("again").await?.text, "ok");
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn provider_and_tool_unwind_through_run_guard() -> Test {
    unwinding(false).await?;
    unwinding(true).await
}
