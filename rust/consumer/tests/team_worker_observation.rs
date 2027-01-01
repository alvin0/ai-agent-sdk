//! A busy worker observer reads in order without holding back the model.
use ai_agent_sdk::{Agent, Chunk, Event, Finish, ModelRequest, Team, model_stream, team::Task};
use serde_json::Value;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{sync::Notify, time::timeout};
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn agent() -> Result<Agent, ai_agent_sdk::Error> {
    Agent::builder("alpha")
        .model("offline", "gpt-6-luna")
        .instructions("Answer")
        .build()
}

#[tokio::test(start_paused = true)]
async fn first_model_request_is_independent_of_worker_observer_latency() -> Test {
    let rows: Value = serde_json::from_str(include_str!("team_worker_observation.json"))?;
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let asked = Arc::new(Notify::new());
    let sent = asked.clone();
    let block = release.clone();
    let begun = entered.clone();
    let log = Arc::new(Mutex::new(Vec::new()));
    let entries = log.clone();
    let worker = agent()?.session().model_provider("offline", move |_: ModelRequest| {
        sent.notify_one();
        model_stream([Chunk::text_end(0, "alpha 1"), Chunk::Finish(Finish::Stop)])
    });
    let team = Team::from_lead(worker)
        .observer_timeout(Duration::from_secs(3))
        .on_worker_event(move |_, event| {
            let first = matches!(event, Event::AgentStart);
            if first || matches!(event, Event::AgentEnd) {
                entries.lock().unwrap_or_else(|e| e.into_inner()).push(event.kind());
            }
            hold_start(first, block.clone(), begun.clone())
        })
        .open()?;
    let task = team
        .spawn(Task {
            name: "alpha".into(),
            task: "first".into(),
            ..Task::default()
        })
        .await?;
    timeout(Duration::from_secs(2), entered.notified()).await?;
    let started = timeout(Duration::from_millis(700), asked.notified()).await.is_ok();
    release.notify_one();
    let answer = timeout(Duration::from_secs(3), task.result()).await??;
    team.close().await?;
    assert_eq!(answer.text, "alpha 1");
    let notices = log.lock().map_err(|_| "event log")?;
    assert_eq!(*notices, ["agent-start", "agent-end"]);
    for row in rows.as_array().ok_or("missing cases")? {
        let calls = row.get("calls").ok_or("missing calls")?;
        assert_eq!(started, calls.get("worker") == Some(&Value::from(0)));
    }
    Ok(())
}

fn wait_for_worker(finished: Arc<std::sync::atomic::AtomicBool>) -> impl ai_agent_sdk::Model {
    use std::sync::atomic::{AtomicU32, Ordering};
    let index = AtomicU32::new(0);
    move |_: ModelRequest| {
        let next = match index.fetch_add(1, Ordering::SeqCst) {
            0 => Some(("spawn_agent", serde_json::json!({"name":"alpha","task":"first"}))),
            1 => Some(("wait_agents", serde_json::json!({"targets":["alpha"]}))),
            _ => None,
        };
        if let Some((name, args)) = next {
            return model_stream([Chunk::tool_call(0, name, name, args), Chunk::Finish(Finish::ToolCalls)]);
        }
        let text = if finished.load(Ordering::SeqCst) {
            "delivered"
        } else {
            "too soon"
        };
        model_stream([Chunk::text_end(0, text), Chunk::Finish(Finish::Stop)])
    }
}

#[tokio::test(start_paused = true)]
async fn waiting_lead_receives_the_result_after_the_worker_observer() -> Test {
    use std::sync::atomic::AtomicBool;
    let delivered = Arc::new(AtomicBool::new(false));
    let lead = Agent::builder("lead")
        .model("offline", "gpt-6-luna")
        .instructions("Lead")
        .build()?
        .session()
        .model_provider("offline", wait_for_worker(delivered.clone()));
    let worker = agent()?.session().model_provider("offline", move |_: ModelRequest| {
        model_stream([Chunk::text_end(0, "alpha 1"), Chunk::Finish(Finish::Stop)])
    });
    let team = Team::builder(lead, worker)
        .on_worker_event(move |_, event| hold_end(event, delivered.clone()))
        .open()?;
    let answer = timeout(Duration::from_secs(10), team.run("hi")).await??;
    team.close().await?;
    assert_eq!(answer.text, "delivered");
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn worker_observer_timeouts_match_the_recorded_schedule() -> Test {
    let cases: Vec<Value> = serde_json::from_str(include_str!("team_worker_observation.json"))?;
    for case in cases {
        let mode = case.get("mode").and_then(Value::as_str).ok_or("mode")?;
        let start = tokio::time::Instant::now();
        let log = Arc::new(Mutex::new(Vec::new()));
        let team = observed_worker(mode.to_owned(), start, log.clone())?;
        let task = team
            .spawn(Task {
                name: "alpha".into(),
                task: "hi".into(),
                ..Task::default()
            })
            .await?;
        let answer = timeout(Duration::from_secs(20), task.result()).await??;
        let at = serde_json::to_value(start.elapsed().as_millis())?;
        assert_eq!(answer.text, "alpha 1");
        team.close().await?;
        let recorded = log.lock().map_err(|_| "log")?;
        assert_eq!(
            Some(&*recorded),
            case.get("notices").and_then(Value::as_array),
            "{mode}"
        );
        assert_eq!(Some(&at), case.pointer("/calls/answered"), "{mode}");
    }
    Ok(())
}

fn observed_worker(
    mode: String,
    start: tokio::time::Instant,
    log: Arc<Mutex<Vec<Value>>>,
) -> Result<Team, ai_agent_sdk::Error> {
    let worker = agent()?.session().model_provider("offline", |_: ModelRequest| {
        model_stream([Chunk::delta(0, "alpha 1"), Chunk::Finish(Finish::Stop)])
    });
    Team::from_lead(worker)
        .observer_timeout(Duration::from_secs(1))
        .on_worker_event(move |_, event| {
            let mut entries = log.lock().unwrap_or_else(|e| e.into_inner());
            entries.push(serde_json::json!([event.kind(), start.elapsed().as_millis()]));
            worker_wait(mode.clone(), entries.len())
        })
        .open()
}

async fn worker_wait(mode: String, index: usize) -> Result<(), ai_agent_sdk::Error> {
    match mode.as_str() {
        "fast" => return Ok(()),
        "lag" => tokio::time::sleep(Duration::from_millis(500)).await,
        "never" => std::future::pending::<()>().await,
        "errors" if matches!(index, 2 | 3) => return Err(ai_agent_sdk::Error::host("worker rejected")),
        _ if index == 1 || mode == "slow" => tokio::time::sleep(Duration::from_millis(1500)).await,
        _ => {}
    }
    Ok(())
}

async fn hold_start(first: bool, block: Arc<Notify>, begun: Arc<Notify>) -> Result<(), ai_agent_sdk::Error> {
    if first {
        begun.notify_one();
        block.notified().await;
    }
    Ok(())
}

async fn hold_end(event: Event, finished: Arc<std::sync::atomic::AtomicBool>) -> Result<(), ai_agent_sdk::Error> {
    if matches!(event, Event::AgentEnd) {
        tokio::time::sleep(Duration::from_millis(500)).await;
        finished.store(true, std::sync::atomic::Ordering::SeqCst);
    }
    Ok(())
}
