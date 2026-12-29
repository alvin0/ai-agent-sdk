//! Scenario 10. The TypeScript comparison reads these same observations from parity.json.
use ai_agent_sdk::{
    Agent, Cancel, Chunk, Content, Error, Finish, Model, ModelRequest, ModelStream, Runtime, Team, model_stream,
    runtime::{ObservationEvent, ObservationPhase},
    team::{Delivery, Limits, Task},
};
use futures_util::{StreamExt, stream};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};
use tokio::sync::Semaphore;

type Test = Result<(), Box<dyn std::error::Error>>;

fn fixture() -> Result<Value, serde_json::Error> {
    serde_json::from_str(include_str!("parity.json"))
}

struct Script {
    started: Semaphore,
    finish: Semaphore,
    busy: std::sync::OnceLock<String>,
    idle: std::sync::OnceLock<String>,
    asks: AtomicU32,
    dropped: Semaphore,
}

impl Script {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            started: Semaphore::new(0),
            finish: Semaphore::new(0),
            busy: Default::default(),
            idle: Default::default(),
            asks: AtomicU32::new(0),
            dropped: Semaphore::new(0),
        })
    }

    async fn pending(&self, count: u32) -> Test {
        tokio::time::timeout(Duration::from_secs(5), self.started.acquire_many(count))
            .await??
            .forget();
        Ok(())
    }
}

struct Reading(Arc<Script>);

impl Drop for Reading {
    fn drop(&mut self) {
        self.0.dropped.add_permits(1);
    }
}

struct WorkerModel(Arc<Script>);

fn incoming(request: &ModelRequest) -> String {
    request
        .messages
        .iter()
        .flat_map(|message| message.blocks())
        .filter_map(|block| match block {
            Content::Text(text) => Some(text),
            _ => None,
        })
        .last()
        .unwrap_or_default()
        .to_owned()
}

impl Model for WorkerModel {
    fn stream(&self, request: ModelRequest) -> ModelStream {
        let state = self.0.clone();
        let input = incoming(&request);
        let third = input == "idle evidence";
        let second = input == "new evidence";
        let failed = input == "Read beta";
        let start = stream::once(async move {
            let _reading = Reading(state.clone());
            if third {
                assert!(state.idle.set(input).is_ok());
            } else if second {
                assert!(state.busy.set(input).is_ok());
            } else {
                state.started.add_permits(1);
                state
                    .finish
                    .acquire()
                    .await
                    .map_err(|e| Error::host(e.to_string()))?
                    .forget();
            }
            if failed {
                return Err(Error::model("OFFLINE", "offline"));
            }
            Ok(Chunk::text_start(0))
        });
        let text = if third {
            "alpha 3"
        } else if second {
            "alpha 2"
        } else {
            "alpha 1"
        };
        ModelStream::new(start.chain(model_stream([
            Chunk::delta(0, text),
            Chunk::text_end(0, text),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::Stop),
        ])))
    }
}

struct Lead(Arc<Script>);

impl Model for Lead {
    fn stream(&self, request: ModelRequest) -> ModelStream {
        let (name, args) = match self.0.asks.fetch_add(1, Ordering::SeqCst) {
            0 => (
                "spawn_agent",
                json!({"name":"worker","task":"Read worker","context":"fresh"}),
            ),
            1 => ("wait_agents", json!({"targets":["worker"]})),
            _ => return ModelStream::new(model_stream([Chunk::text_end(0, "done"), Chunk::Finish(Finish::Stop)])),
        };
        assert!(request.tools.iter().any(|tool| tool.name == name));
        ModelStream::new(model_stream([
            Chunk::tool_call(0, name, name, args),
            Chunk::Finish(Finish::ToolCalls),
        ]))
    }
}

fn open(script: &Arc<Script>) -> Result<Team, Error> {
    let lead = Agent::builder("lead")
        .model("offline", "gpt-6-luna")
        .instructions("Lead.")
        .build()?;
    let worker = Agent::builder("worker")
        .model("offline", "gpt-6-luna")
        .instructions("Work.")
        .build()?;
    Team::builder(
        lead.session().model_provider("offline", Lead(script.clone())),
        worker.session().model_provider("offline", WorkerModel(script.clone())),
    )
    .limits(Limits {
        workers: Some(2),
        ..Default::default()
    })
    .open()
}

fn task(name: &str) -> Task {
    Task {
        name: name.into(),
        task: format!("Read {name}"),
        ..Default::default()
    }
}

async fn roster(team: &Team) -> Vec<String> {
    team.workers()
        .await
        .into_iter()
        .map(|worker| worker.name().to_owned())
        .collect()
}

type Traces = tokio::sync::mpsc::UnboundedReceiver<String>;

fn observed_team(script: &Arc<Script>) -> Result<(Team, Runtime, Traces), Error> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let runtime = Runtime::builder()
        .model_provider("offline", WorkerModel(script.clone()))
        .observer(move |event: &ObservationEvent| {
            if event.phase == ObservationPhase::Start && event.call.is_none() {
                let _ = tx.send(event.correlation.trace_id.clone());
            }
            Ok(())
        })
        .build()?;
    let lead = Agent::builder("lead")
        .model("offline", "gpt-6-luna")
        .instructions("Lead.")
        .build()?;
    let worker = Agent::builder("worker")
        .model("offline", "gpt-6-luna")
        .instructions("Work.")
        .build()?;
    let team = Team::builder(runtime.session(&lead), runtime.session(&worker))
        .limits(Limits {
            workers: Some(2),
            ..Default::default()
        })
        .open()?;
    Ok((team, runtime, rx))
}

#[tokio::test]
async fn parallel_mail_and_failure() -> Test {
    let script = Script::new();
    let (team, runtime, mut rx) = observed_team(&script)?;
    let first = team.spawn(task("alpha")).await?;
    let second = team.spawn(task("beta")).await?;
    script.pending(2).await?;
    let order = roster(&team).await;
    let limit = team.spawn(task("extra")).await.err().ok_or("expected limit")?;
    let (Error::Tool { message, .. } | Error::Limit { message, .. }) = limit else {
        return Err(limit.into());
    };
    assert_eq!(fixture()?.pointer("/team/limit"), Some(&json!(message)));
    team.send(("lead", "alpha"), "new evidence", Delivery::Wake).await?;
    script.finish.add_permits(2);
    let answer = tokio::time::timeout(Duration::from_secs(5), first.result()).await??;
    let failed = tokio::time::timeout(Duration::from_secs(5), second.result())
        .await?
        .is_err()
        .then(|| second.name());
    assert!(first.last_report().is_some());
    assert!(second.last_report().is_some());
    let usage = team.usage().await;
    let alpha = usage
        .iter()
        .find(|row| row.name == "alpha")
        .ok_or("missing worker accounting")?;
    assert_eq!(alpha.model_calls, 2);
    assert_eq!(alpha.usage.total_tokens, Some(14));
    assert!(alpha.attached);
    let observed = json!({"order":order,"message":script.busy.get(),"answer":answer.text,"failed":failed});
    assert_eq!(fixture()?.pointer("/team/parallel"), Some(&observed));
    first.send("idle evidence", Delivery::Wake).await?;
    let idle = tokio::time::timeout(Duration::from_secs(5), first.result()).await??;
    let usage = team.usage().await;
    let alpha = usage
        .iter()
        .find(|row| row.name == "alpha")
        .ok_or("missing worker usage")?;
    let mut traces = std::collections::BTreeSet::new();
    for _ in 0..4 {
        traces.insert(
            tokio::time::timeout(Duration::from_secs(5), rx.recv())
                .await?
                .ok_or("no trace")?,
        );
    }
    let idle = json!({"text":idle.text,"message":script.idle.get(),"calls":alpha.model_calls,
        "tokens":alpha.usage.total_tokens,"traces":traces.len()});
    assert_eq!(fixture()?.pointer("/team/idle"), Some(&idle));
    assert_eq!(runtime.usage().runs, 4);
    assert_eq!(runtime.usage().tokens.total_tokens, Some(21));
    team.close().await?;
    runtime.close(Duration::from_secs(1)).await;
    Ok(())
}

#[tokio::test]
async fn lead_cancels_while_waiting() -> Test {
    let script = Script::new();
    let team = open(&script)?;
    let stop = Cancel::new();
    let cancel = async {
        script.pending(1).await?;
        stop.cancel("no more work");
        Ok::<_, Box<dyn std::error::Error>>(())
    };
    let run = team.run_with_cancel("delegate", stop.clone());
    let (result, stopped) = tokio::time::timeout(Duration::from_secs(5), async { tokio::join!(run, cancel) }).await?;
    stopped?;
    let Err(Error::Cancelled { reason }) = result else {
        return Err(format!("unexpected result {result:?}").into());
    };
    let observed = json!({"reason":reason,"remaining":roster(&team).await});
    assert_eq!(fixture()?.pointer("/team/cancel"), Some(&observed));
    team.close().await?;
    Ok(())
}

#[tokio::test]
async fn closes_with_outstanding_work() -> Test {
    let script = Script::new();
    let team = open(&script)?;
    let worker = team.spawn(task("worker")).await?;
    script.pending(1).await?;
    team.close_worker(&worker).await?;
    let waiting = tokio::time::timeout(Duration::from_secs(5), worker.result())
        .await?
        .is_ok();
    let observed = json!({"waiting":waiting,"remaining":roster(&team).await});
    assert_eq!(fixture()?.pointer("/team/close"), Some(&observed));
    let last = team.spawn(task("last")).await?;
    script.pending(1).await?;
    team.close().await?;
    assert!(last.result().await.is_err());
    team.close().await?;
    Ok(())
}

#[tokio::test]
async fn drop_stops_all_streams_despite_live_handles() -> Test {
    let script = Script::new();
    let team = open(&script)?;
    let alpha = team.spawn(task("alpha")).await?;
    let beta = team.spawn(task("beta")).await?;
    script.pending(2).await?;
    drop(team);
    tokio::time::timeout(Duration::from_secs(5), script.dropped.acquire_many(2))
        .await??
        .forget();
    assert!(alpha.result().await.is_err());
    assert!(beta.result().await.is_err());
    Ok(())
}

#[tokio::test]
async fn lead_runs_through_a_parked_wait() -> Test {
    let script = Script::new();
    let team = open(&script)?;
    let start = async {
        script.pending(1).await?;
        script.finish.add_permits(1);
        Ok::<_, Box<dyn std::error::Error>>(())
    };
    let run = team.run("delegate");
    let (answer, started) = tokio::time::timeout(Duration::from_secs(5), async { tokio::join!(run, start) }).await?;
    started?;
    assert_eq!(answer?.text, "done");
    assert!(script.asks.load(Ordering::SeqCst) >= 3);
    team.close().await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn a_worker_deadline_is_local_to_its_task() -> Test {
    let script = Script::new();
    let lead = Agent::builder("lead")
        .model("offline", "gpt-6-luna")
        .instructions("Lead.")
        .build()?;
    let worker = Agent::builder("worker")
        .model("offline", "gpt-6-luna")
        .instructions("Work.")
        .build()?;
    let team = Team::builder(
        lead.session().model_provider("offline", |_: ModelRequest| {
            model_stream([Chunk::text_end(0, "done"), Chunk::Finish(Finish::Stop)])
        }),
        worker.session().model_provider("offline", WorkerModel(script.clone())),
    )
    .limits(Limits {
        worker_timeout_ms: Some(40),
        ..Default::default()
    })
    .open()?;
    let worker = team.spawn(task("reader")).await?;
    script.pending(1).await?;
    let result = tokio::time::timeout(Duration::from_secs(5), worker.result()).await?;
    assert!(result.is_err());
    assert!(worker.last_report().is_some());
    assert_eq!(team.run("Report").await?.text, "done");
    team.close().await?;
    Ok(())
}

#[tokio::test]
async fn a_closed_handle_cannot_address_a_replacement_or_another_team() -> Test {
    let state = Script::new();
    let first = open(&state)?;
    let other = open(&state)?;
    let old = first.spawn(task("reader")).await?;
    let current = other.spawn(task("reader")).await?;
    state.pending(2).await?;
    assert!(other.close_worker(&old).await.is_err());
    first.close_worker(&old).await?;
    let new = first.spawn(task("reader")).await?;
    state.pending(1).await?;
    assert!(old.send("too late", Delivery::Wake).await.is_err());
    assert!(first.close_worker(&old).await.is_err());
    state.finish.add_permits(2);
    assert_eq!(new.result().await?.text, "alpha 1");
    assert_eq!(current.result().await?.text, "alpha 1");
    first.close().await?;
    other.close().await?;
    Ok(())
}
