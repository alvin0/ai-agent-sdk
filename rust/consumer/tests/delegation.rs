//! Scenario 10. Delegate by model calls and wait for both real tool bodies.
mod loopback;
#[path = "delegation/peer.rs"]
mod peer;
#[path = "delegation/script.rs"]
mod script;
#[path = "loopback/thread.rs"]
mod thread;

use ai_agent_sdk::{
    Agent, Cancel, Error, FunctionTool, Limits, Response, Runtime, Team,
    runtime::{CallKind, ObservationEvent, ObservationPhase},
    tool,
};
use peer::Peer;
use script::{Mock, Script};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex, atomic::Ordering::SeqCst},
    time::Duration,
};
use tokio::{sync::Semaphore, time::timeout};

type Test = Result<(), Box<dyn std::error::Error>>;
const BOUND: Duration = Duration::from_secs(10);

struct State {
    started: Semaphore,
    models: Semaphore,
    release: Semaphore,
    finished: Semaphore,
    called: Mutex<Vec<String>>,
    stopped: Mutex<Vec<String>>,
}

impl State {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            started: Semaphore::new(0),
            models: Semaphore::new(0),
            release: Semaphore::new(0),
            finished: Semaphore::new(0),
            called: Mutex::default(),
            stopped: Mutex::default(),
        })
    }

    async fn ready(&self) -> Test {
        // Both tools have entered execution and the lead has called wait_agents.
        self.started.acquire_many(2).await?.forget();
        self.models.acquire_many(5).await?.forget();
        Ok(())
    }

    fn record(&self, event: &ObservationEvent) {
        if event.phase == ObservationPhase::End && event.call.is_some_and(|call| call.kind == CallKind::Model) {
            self.models.add_permits(1);
        }
    }

    async fn inspect(self: Arc<Self>, args: Args, cancel: Cancel, script: Arc<Script>) -> Result<String, Error> {
        let _guard = Guard(self.clone(), cancel, args.worker.clone());
        self.called
            .lock()
            .map_err(|_| Error::host("lock"))?
            .push(args.worker.clone());
        self.started.add_permits(1);
        self.release
            .acquire()
            .await
            .map_err(|_| Error::host("release"))?
            .forget();
        if args.worker == "beta" && script.mode == "tool" {
            return Err(Error::tool("inspect failed"));
        }
        Ok(format!("checked {}", args.worker))
    }

    fn tool(self: &Arc<Self>, script: Arc<Script>) -> FunctionTool {
        let state = self.clone();
        let schema = json!({"type":"object","properties":{"worker":{"type":"string"}},"required":["worker"]});
        tool("inspect", "Read data", schema, move |args: Args, context| {
            state.clone().inspect(args, context.cancel, script.clone())
        })
    }
}

#[derive(Deserialize)]
struct Args {
    worker: String,
}

// On cancellation the host retires the future. A tool must already see its
// cancellation reason when its resources are released.
struct Guard(Arc<State>, Cancel, String);

impl Drop for Guard {
    fn drop(&mut self) {
        if self.1.reason().is_some() {
            self.0
                .stopped
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(self.2.clone());
        }
        self.0.finished.add_permits(1);
    }
}

fn open(runtime: &Runtime, script: Arc<Script>, state: &Arc<State>) -> Result<Team, Error> {
    let lead = Agent::builder("lead")
        .model("local", "gpt-6-luna")
        .instructions("Lead.")
        .build()?;
    let limits = Limits {
        total_tokens: (script.mode == "budget").then_some(20),
        ..Default::default()
    };
    let worker = Agent::builder("worker")
        .model("local", "gpt-6-luna")
        .instructions("Work.")
        .tool(state.tool(script))
        .build()?;
    Team::builder(runtime.session(&lead).limits(limits), runtime.session(&worker)).open()
}

async fn perform(team: &Team, state: &State, mode: &str) -> Result<String, Box<dyn std::error::Error>> {
    if mode == "budget" {
        let answer = team.run("delegate").await?;
        assert_eq!(answer.reason.kind(), "budget-exhausted");
        return Ok(answer.text);
    }
    let cancel = Cancel::new();
    let mut run = std::pin::pin!(team.run_with_cancel("delegate", cancel.clone()));
    tokio::select! {
        result = &mut run => return Err(format!("early completion {result:?}").into()),
        started = state.ready() => started?,
    }
    match mode {
        "drop" => return Ok(String::new()),
        "cancel" => cancel.cancel("stop"),
        "close" => team.close().await?,
        _ => state.release.add_permits(2),
    }
    match run.await {
        Ok(Response { text, .. }) => Ok(text),
        Err(Error::Cancelled { reason }) => Ok(reason),
        Err(error) => Err(error.into()),
    }
}

fn names(lock: &Mutex<Vec<String>>) -> Vec<String> {
    let mut names = lock.lock().unwrap_or_else(|e| e.into_inner()).clone();
    names.sort();
    names
}

fn verify_bills(script: &Script, result: &str, usage: ai_agent_sdk::Usage, bill: u64) {
    let reports = bill / 31;
    assert_eq!(usage.cache_read_tokens, Some(7 * reports));
    assert_eq!(usage.cache_write_tokens, Some(11 * reports));
    assert_eq!(usage.reasoning_tokens, Some(reports));
    if result == "lead done" {
        assert!(script.heard_results.load(SeqCst));
    }
    assert_eq!(script.saw_tool_error.load(SeqCst), script.mode == "tool");
}

async fn check(team: Team, script: &Script, state: &State, result: String) -> Test {
    let fixture: Value = serde_json::from_str(include_str!("parity.json"))?;
    let mode = script.mode.as_str();
    if mode == "drop" {
        drop(team);
        state.finished.acquire_many(2).await?.forget();
        assert_eq!(names(&state.stopped), ["alpha", "beta"]);
        return Ok(());
    }
    if mode != "budget" {
        state.finished.acquire_many(2).await?.forget();
    }
    let members = team
        .usage()
        .await
        .into_iter()
        .map(|row| json!({"name":row.name,"tokens":row.usage.total_tokens,"calls":row.model_calls}))
        .collect::<Vec<_>>();
    let total = team.total_usage().await;
    if mode == "success" || mode == "failure" {
        assert_eq!(total.authoritative, mode == "success");
    }
    let bill = total.usage.total_tokens.ok_or("missing team total")?;
    let observed = json!({"result":result,"called":names(&state.called),"stopped":names(&state.stopped),
        "members":members,"total":bill});
    assert_eq!(Some(&observed), fixture.pointer(&format!("/delegation/{mode}")));
    verify_bills(script, &result, total.usage, bill);
    team.close().await?;
    assert_eq!(team.total_usage().await.usage, total.usage);
    Ok(())
}

async fn exercise(mode: &str, http: bool) -> Test {
    let script = Script::new(mode);
    let state = State::new();
    let events = state.clone();
    let (register, observer) = thread::marker();
    let builder = Runtime::builder()
        .observe_calls()
        .observer(move |event: &ObservationEvent| {
            register();
            events.record(event);
            Ok(())
        });
    let (peer, runtime) = if http {
        let (peer, model) = Peer::listen(script.clone()).await?;
        (Some(peer), builder.model_provider("local", model).build()?)
    } else {
        (None, builder.model_provider("local", Mock(script.clone())).build()?)
    };
    let team = open(&runtime, script.clone(), &state)?;
    let result = perform(&team, &state, mode).await?;
    check(team, &script, &state, result).await?;
    let closed = runtime.close(BOUND).await;
    assert_eq!(closed.aborted, 0);
    drop(runtime);
    if let Some(peer) = peer {
        peer.close().await?;
    }
    thread::stopped(observer).await?;
    Ok(())
}

async fn compare(http: bool) -> Test {
    for mode in ["success", "failure", "tool", "cancel", "close", "drop", "budget"] {
        timeout(BOUND, exercise(mode, http))
            .await
            .map_err(|_| format!("stalled in {mode}"))??;
    }
    Ok(())
}

#[tokio::test]
async fn delegates_with_a_mock_model() -> Test {
    compare(false).await
}

#[tokio::test]
async fn delegates_over_loopback_http() -> Test {
    compare(true).await
}

#[tokio::test]
async fn closed_dropped_and_foreign_handles_are_distinguishable() -> Test {
    use ai_agent_sdk::team::{Delivery, Task, TeamError};
    let task = Task {
        name: "alpha".into(),
        task: "Read alpha".into(),
        ..Task::default()
    };
    let script = Script::new("success");
    let runtime = Runtime::builder()
        .model_provider("local", Mock(script.clone()))
        .build()?;
    let state = State::new();
    let first = open(&runtime, script.clone(), &state)?;
    let second = open(&runtime, script, &state)?;
    let worker = first.spawn(task.clone()).await?;
    assert!(matches!(
        second.close_worker(&worker).await,
        Err(Error::Team(TeamError::ForeignWorker))
    ));
    let _other = second.spawn(task.clone()).await?;
    assert!(matches!(
        second.close_worker(&worker).await,
        Err(Error::Team(TeamError::ForeignWorker))
    ));
    first.close_worker(&worker).await?;
    assert!(matches!(
        worker.send("again", Delivery::Quiet).await,
        Err(Error::Team(TeamError::Detached))
    ));
    first.close().await?;
    assert!(matches!(first.spawn(task).await, Err(Error::Team(TeamError::Closed))));
    drop(first);
    assert!(matches!(
        worker.send("again", Delivery::Quiet).await,
        Err(Error::Team(TeamError::Dropped))
    ));
    second.close().await?;
    runtime.close(BOUND).await;
    Ok(())
}

#[tokio::test]
async fn reusing_a_worker_name_keeps_the_bill_of_the_previous_session() -> Test {
    use ai_agent_sdk::{Chunk, Finish, ModelRequest, model_stream, team::Task};
    let agent = Agent::builder("reader").model("local", "gpt-6-luna").build()?;
    let session = || {
        agent.session().model_provider("local", |_: ModelRequest| {
            model_stream([
                Chunk::text_end(0, "checked"),
                Chunk::usage(5, 2),
                Chunk::Finish(Finish::Stop),
            ])
        })
    };
    let team = Team::builder(session(), session()).open()?;
    for _ in 0..2 {
        let worker = team
            .spawn(Task {
                name: "review".into(),
                task: "Check the plan".into(),
                ..Task::default()
            })
            .await?;
        assert_eq!(worker.result().await?.text, "checked");
        team.close_worker(&worker).await?;
    }
    team.close().await?;
    assert_eq!(team.total_usage().await.usage.total_tokens, Some(14));
    Ok(())
}
