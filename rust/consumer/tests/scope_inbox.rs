//! One lifecycle owns late results across a session and direct calls with separate scopes.
use ai_agent_sdk::{
    Agent, Cancel, Chunk, Error, Finish, History, HistoryWrite, Hook, HookEvent, HookOutput, ModelRequest, Session,
    model_stream, run_agent,
};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::sync::Notify;

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[derive(Default)]
struct Capture {
    calls: AtomicUsize,
    requests: Mutex<Vec<bool>>,
    started: std::sync::OnceLock<Cancel>,
    release: Notify,
    returned: Notify,
}

impl Capture {
    async fn submit(self: Arc<Self>, cancel: Cancel) -> Result<HookOutput, Error> {
        let reply = HookOutput::default();
        if self.calls.fetch_add(1, Ordering::Relaxed) > 0 {
            return Ok(reply);
        }
        self.started.set(cancel).map_err(|_| Error::host("extra invocation"))?;
        self.release.notified().await;
        self.returned.notify_one();
        Ok(reply.additional_context("report from the first hook"))
    }

    fn adapter(self: &Arc<Self>) -> impl ai_agent_sdk::Model + use<> {
        let seen = self.clone();
        move |request: ModelRequest| {
            let added = json!(request.messages)
                .to_string()
                .contains("report from the first hook");
            seen.requests.lock().unwrap_or_else(|e| e.into_inner()).push(added);
            model_stream([
                Chunk::text_start(0),
                Chunk::delta(0, "ok"),
                Chunk::text_end(0, "ok"),
                Chunk::Finish(Finish::Stop),
            ])
        }
    }
}

async fn invoke(direct: bool, owner: &mut Session, agent: &Agent, trace: &Arc<Capture>) -> Test {
    if direct {
        let mut history = History::new(Default::default())?;
        history.append(HistoryWrite::user("prompt", "hi"))?;
        let builder = agent
            .session()
            .lifecycle_scope(owner.lifecycle_scope())
            .model_provider("p", trace.adapter());
        run_agent(builder, history)?.finish().await.0?;
    } else {
        owner.run("hi").await?;
    }
    Ok(())
}

async fn exchange(from: bool, to: bool, reset: bool, expected: &Value) -> Test {
    let trace = Arc::new(Capture::default());
    let hook = trace.clone();
    let agent = Agent::builder("desk").model("p", "gpt-6-luna").build()?;
    let mut owner = agent
        .session()
        .model_provider("p", trace.adapter())
        .lifecycle_hook(Hook::new(HookEvent::SessionStart), |_| async {
            Ok(HookOutput::default())
        })
        .lifecycle_hook(Hook::new(HookEvent::UserPromptSubmit).background(true), move |call| {
            hook.clone().submit(call.cancel)
        })
        .open()?;
    invoke(from, &mut owner, &agent, &trace).await?;
    let signal = trace.started.get().ok_or("missing prompt")?;
    if reset {
        owner.reset().await?;
        tokio::time::timeout(Duration::from_secs(2), signal.cancelled()).await?;
    }
    // Rust reset waits for SessionEnd. TypeScript also tests the earlier synchronous return from reset.
    assert_eq!(Some(json!(signal.reason().is_some())).as_ref(), expected.get("settled"));
    trace.release.notify_one();
    if !reset {
        tokio::time::timeout(Duration::from_secs(2), trace.returned.notified()).await?;
        tokio::task::yield_now().await;
    }
    invoke(to, &mut owner, &agent, &trace).await?;
    let seen = trace.requests.lock().map_err(|_| "requests")?.clone();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen.last().copied(), expected.get("received").and_then(Value::as_bool));
    assert_eq!(Some(&json!(trace.calls.load(Ordering::Relaxed))), expected.get("count"));
    owner.close().await?;
    Ok(())
}

#[tokio::test]
async fn scopes_and_session_drain_one_shared_generation() -> Test {
    let rows: Vec<Value> = serde_json::from_str(include_str!("scope_inbox.json"))?;
    let mut recorded = rows.iter();
    for reset in [false, true] {
        for (from, to) in [(true, false), (false, true), (true, true)] {
            exchange(from, to, reset, recorded.next().ok_or("missing case")?).await?;
        }
    }
    assert!(recorded.next().is_none());
    Ok(())
}
