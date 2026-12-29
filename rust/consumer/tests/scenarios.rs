//! Match the 0.1.19 offline fixture, including the next request after an interruption.
mod common;
use ai_agent_sdk::{
    Cancel, Chunk, EndReason, Error, Event, Finish, FunctionTool, Limits, Model, ModelRequest, ModelStream, Response,
    Session, ToolContext, tool,
};
use common::{QUESTION, Test, answer, helper, request_view};
use futures_util::{StreamExt, stream};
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

struct Calls {
    name: &'static str,
    requests: mpsc::Sender<Value>,
    turn: AtomicUsize,
    active: Arc<AtomicUsize>,
}

fn batches(name: &str) -> &'static [&'static str] {
    match name {
        "parallel" => &["abcXd"],
        "many" => &["ab", "cd"],
        "calls" => &["ab"],
        "step" | "tokens" | "tool" | "timeout" | "abandon" => &["a"],
        _ => &[],
    }
}

fn batch(ids: &str) -> Vec<Chunk> {
    let mut items = Vec::new();
    for (index, id) in (0..).zip(ids.chars()) {
        items.push(Chunk::tool_call(
            index,
            id.to_string(),
            if id == 'X' { "x" } else { "t" },
            json!({}),
        ));
    }
    items.push(Chunk::usage(5, 2));
    items.push(Chunk::Finish(Finish::ToolCalls));
    items
}

struct Active(Arc<AtomicUsize>);

impl Active {
    fn enter(count: Arc<AtomicUsize>) -> Self {
        count.fetch_add(1, Ordering::SeqCst);
        Self(count)
    }
}

impl Drop for Active {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Model for Calls {
    fn stream(&self, request: ModelRequest) -> ModelStream {
        assert!(self.requests.send(request_view(request)).is_ok());
        let turn = self.turn.fetch_add(1, Ordering::SeqCst);
        match (self.name, turn) {
            ("failed", 0) => ModelStream::new(stream::iter([Err(Error::model("SERVER", "bad"))])),
            ("model-time", 0) => {
                let alive = Active::enter(self.active.clone());
                ModelStream::new(stream::once(async move {
                    let _guard = alive;
                    pending().await
                }))
            }
            ("text", 0) => {
                ModelStream::new(stream::iter(answer().into_iter().take(2).map(Ok)).chain(stream::pending()))
            }
            _ => {
                let chunks = batches(self.name).get(turn).map_or_else(answer, |ids| batch(ids));
                ModelStream::new(stream::iter(chunks.into_iter().map(Ok)))
            }
        }
    }
}

#[derive(Clone)]
struct Bodies {
    name: &'static str,
    executions: mpsc::Sender<String>,
    active: Arc<AtomicUsize>,
    highest: Arc<AtomicUsize>,
}

impl Bodies {
    async fn execute(self, ctx: ToolContext) -> Result<Value, Error> {
        let _guard = Active::enter(self.active.clone());
        let active = self.active.load(Ordering::SeqCst);
        self.highest.fetch_max(active, Ordering::SeqCst);
        assert!(active <= 2);
        assert!(self.executions.send(ctx.call_id.clone()).is_ok());
        if ctx.call_id == "X" {
            assert_eq!(active, 1);
        }
        match self.name {
            "tool" => {
                ctx.cancel.cancel("stop");
                pending().await
            }
            "timeout" | "abandon" => pending().await,
            "parallel" => sleep(Duration::from_millis(if ctx.call_id == "a" { 20 } else { 3 })).await,
            _ => (),
        }
        Ok(json!(ctx.call_id))
    }

    fn make(&self, name: &'static str) -> FunctionTool {
        let bodies = self.clone();
        let t = tool(name, name, json!({"type":"object"}), move |_: Value, ctx| {
            bodies.clone().execute(ctx)
        });
        match (self.name, name) {
            ("timeout", _) => t.parallel().timeout(Duration::from_millis(15)),
            (_, "t") => t.parallel(),
            _ => t,
        }
    }
}

struct Case {
    session: Session,
    cancel: Cancel,
    requests: mpsc::Receiver<Value>,
    executions: mpsc::Receiver<String>,
    highest: Arc<AtomicUsize>,
    active: Arc<AtomicUsize>,
}

impl Case {
    fn new(name: &'static str) -> Result<Self, Error> {
        let (sender, requests) = mpsc::channel();
        let (executed, executions) = mpsc::channel();
        let active = Arc::new(AtomicUsize::default());
        let highest = Arc::new(AtomicUsize::default());
        let tools = Bodies {
            name,
            executions: executed,
            active: active.clone(),
            highest: highest.clone(),
        };
        let mut builder = helper().limits(Limits {
            steps: (name == "step").then_some(1),
            tool_calls: (name == "calls").then_some(1),
            ..Limits::default()
        });
        if !batches(name).is_empty() {
            builder = builder.tool(tools.make("t"));
        }
        if name == "parallel" {
            builder = builder.tool(tools.make("x"));
        }
        let model = Calls {
            name,
            requests: sender,
            turn: AtomicUsize::default(),
            active: active.clone(),
        };
        let session = builder
            .build()?
            .session()
            .limits(Limits {
                parallel: Some(2),
                total_tokens: (name == "tokens").then_some(7),
                model_timeout: (name == "model-time").then_some(Duration::from_millis(15)),
                ..Limits::default()
            })
            .model_provider("mock", model)
            .open()?;
        let cancel = Cancel::new();
        if name == "before" {
            cancel.cancel("stop");
        }
        Ok(Self {
            session,
            cancel,
            requests,
            executions,
            highest,
            active,
        })
    }

    async fn observe(&mut self, name: &str) -> Result<Value, Error> {
        let mut reader = self.session.stream(QUESTION).with_cancel(self.cancel.clone());
        let mut events = Vec::new();
        while let Some(Ok(event)) = reader.next().await {
            events.push(event.kind());
            if name == "text" && matches!(event, Event::TextDelta { .. }) {
                self.cancel.cancel("stop");
            }
        }
        let reply = reader.finish().await;
        assert_eq!(self.active.load(Ordering::SeqCst), 0);
        let report = self
            .session
            .last_report()
            .ok_or_else(|| Error::host("lost accounting"))?;
        let total = report.usage.total_tokens.unwrap_or_default();
        let calls = report.model_calls;
        let mut result = match reply {
            Ok(response) => success(response),
            Err(Error::Cancelled { reason }) => {
                assert_eq!(reason, "stop");
                json!({"error":"cancelled","total":total,"modelCalls":calls})
            }
            Err(Error::Model { code, message, .. }) => {
                json!({"error":code,"message":message,"total":total,"modelCalls":calls})
            }
            Err(error) => return Err(error),
        };
        if result.get("error").is_some() || name == "step" {
            assert_eq!(self.session.run("Again").await?.text, "21 C");
        }
        if name == "parallel" {
            assert_eq!(self.highest.load(Ordering::SeqCst), 2);
        }
        let obj = result.as_object_mut().ok_or_else(|| Error::host("invalid result"))?;
        obj.insert("events".into(), json!(events));
        obj.insert(
            "executions".into(),
            json!(self.executions.try_iter().collect::<Vec<_>>()),
        );
        obj.insert("requests".into(), json!(self.requests.try_iter().collect::<Vec<_>>()));
        Ok(result)
    }
}

fn success(reply: Response) -> Value {
    let reason = match reply.reason {
        EndReason::BudgetExhausted {
            budget,
            forced_final_answer,
        } => json!({
            "kind":reply.reason.kind(), "budget":budget, "forcedFinalAnswer":forced_final_answer,
        }),
        _ => json!({"kind":reply.reason.kind()}),
    };
    json!({"reason":reason, "text":reply.text, "usage":reply.usage, "steps":reply.steps,
           "toolCalls":reply.tool_calls, "modelCalls":reply.report.model_calls})
}

async fn compare(name: &'static str) -> Test {
    let expected: Value = serde_json::from_slice(include_bytes!("parity.json"))?;
    let mut case = Case::new(name)?;
    let actual = timeout(Duration::from_secs(3), case.observe(name)).await??;
    assert_eq!(Some(&actual), expected.get(name), "{name}");
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn concurrent_and_exclusive() -> Test {
    compare("parallel").await
}

#[tokio::test]
async fn multiple_steps() -> Test {
    compare("many").await
}

#[tokio::test]
async fn forced_final_step() -> Test {
    compare("step").await
}

#[tokio::test]
async fn call_budget() -> Test {
    compare("calls").await
}

#[tokio::test]
async fn token_budget() -> Test {
    compare("tokens").await
}

#[tokio::test]
async fn cancel_before_dispatch() -> Test {
    compare("before").await
}

#[tokio::test]
async fn cancel_during_text() -> Test {
    compare("text").await
}

#[tokio::test]
async fn cancel_inside_tool() -> Test {
    compare("tool").await
}

#[tokio::test(start_paused = true)]
async fn tool_deadline() -> Test {
    compare("timeout").await
}

#[tokio::test(start_paused = true)]
async fn model_deadline() -> Test {
    compare("model-time").await
}

#[tokio::test]
async fn model_error() -> Test {
    compare("failed").await
}

async fn reused(mut case: Case, name: &str) -> Test {
    assert_eq!(case.active.load(Ordering::SeqCst), 0);
    let fixture: Value = serde_json::from_slice(include_bytes!("parity.json"))?;
    let expected = fixture.get(name).ok_or("missing case")?;
    assert_eq!(case.session.run("Again").await?.text, "21 C");
    let requests = json!(case.requests.try_iter().collect::<Vec<_>>());
    assert_eq!(Some(&requests), expected.get("requests"));
    Ok(())
}

#[tokio::test]
async fn drop_reader_during_text() -> Test {
    let mut case = Case::new("text")?;
    let mut reader = case.session.stream(QUESTION);
    while let Some(event) = reader.next().await {
        if matches!(event?, Event::TextDelta { .. }) {
            break;
        }
    }
    drop(reader);
    reused(case, "text").await
}

#[tokio::test(start_paused = true)]
async fn drop_run_during_tool() -> Test {
    let mut case = Case::new("abandon")?;
    assert!(
        timeout(Duration::from_millis(30), case.session.run(QUESTION))
            .await
            .is_err()
    );
    assert_eq!(case.executions.try_iter().collect::<Vec<_>>(), ["a"]);
    reused(case, "tool").await
}

#[tokio::test(start_paused = true)]
async fn pending_read_can_be_cancelled_without_leaking_work() -> Test {
    let mut case = Case::new("abandon")?;
    let signal = Cancel::new();
    let mut run = case.session.stream(QUESTION).with_cancel(signal.clone());
    while let Ok(Some(event)) = timeout(Duration::from_millis(30), run.next()).await {
        event?;
    }
    assert_eq!(case.active.load(Ordering::SeqCst), 1);
    assert!(signal.reason().is_none());
    signal.cancel("stop");
    assert!(matches!(run.finish().await, Err(Error::Cancelled { .. })));
    assert_eq!(case.active.load(Ordering::SeqCst), 0);
    reused(case, "tool").await
}
