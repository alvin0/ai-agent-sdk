//! Time waiting for an existing task uses the same deadline as its continuation.
use super::{Agent, Arc, BatchTest, Chunk, Finish, ModelRequest, Mutex, Team, Value, commands, stream};
use futures_util::StreamExt;
use std::sync::atomic::{AtomicU32, Ordering};
use tokio::sync::Notify;

fn agent(name: &str) -> Result<Agent, ai_agent_sdk::Error> {
    Agent::builder(name)
        .model("offline", "gpt-6-luna")
        .instructions("Work.")
        .build()
}

fn task_lead(reply: Arc<Mutex<Option<String>>>) -> impl ai_agent_sdk::Model {
    use serde_json::json;
    move |request: ModelRequest| {
        let history = commands(&request);
        let next = match history.len() {
            0 => Some(("spawn_agent", json!({"name":"alpha","task":"first"}))),
            1 => Some(("send_input", json!({"target":"alpha","message":"More."}))),
            2 => Some(("wait_agents", json!({"targets":["alpha"]}))),
            _ => None,
        };
        let chunks = if let Some((name, input)) = next {
            [
                Chunk::tool_call(0, format!("lead-{}", history.len()), name, input),
                Chunk::Finish(Finish::ToolCalls),
            ]
        } else {
            if let Ok(mut out) = reply.lock() {
                *out = history.last().cloned();
            }
            [Chunk::text_end(0, "lead 4"), Chunk::Finish(Finish::Stop)]
        };
        stream::iter(chunks.map(Ok))
    }
}

fn delayed_model(first: u64) -> impl ai_agent_sdk::Model {
    let calls = AtomicU32::new(0);
    move |_: ModelRequest| {
        let n = calls.fetch_add(1, Ordering::SeqCst);
        let wait = if n == 0 { first } else { 500 };
        stream::once(async move {
            tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
            Ok(Chunk::text_end(0, format!("alpha {}", n + 1)))
        })
        .chain(stream::iter([Ok(Chunk::Finish(Finish::Stop))]))
    }
}

#[tokio::test(start_paused = true)]
async fn queued_send_input_spends_its_deadline_while_waiting_for_the_worker() -> BatchTest {
    use ai_agent_sdk::team::Limits;
    use tokio::time::{Duration, timeout};
    let fixture: Value = serde_json::from_str(include_str!("../team_deadline_origin.json"))?;
    for (case, first) in [("follow", 900), ("early", 250)] {
        let outcome = Arc::new(Mutex::new(None));
        let lead = agent("lead")?
            .session()
            .model_provider("offline", task_lead(outcome.clone()));
        let worker = agent("worker")?
            .session()
            .model_provider("offline", delayed_model(first));
        let limits = Limits {
            worker_timeout_ms: Some(1000),
            ..Default::default()
        };
        let team = Team::builder(lead, worker).limits(limits).open()?;
        let reply = timeout(Duration::from_secs(5), team.run("hi")).await??;
        team.close().await?;
        let row = fixture.get(case).ok_or("missing followup")?;
        let expected = row
            .get("log")
            .and_then(Value::as_array)
            .and_then(|log| log.last())
            .and_then(Value::as_str)
            .and_then(|s| s.strip_prefix("lead 4: = "))
            .ok_or("missing reply")?;
        assert_eq!(Some(&serde_json::json!(reply.text)), row.get("result"));
        assert_eq!(outcome.lock().map_err(|_| "outcome")?.as_deref(), Some(expected));
    }
    Ok(())
}

// The original worker must still succeed when only a pending wake expires.
fn held_model(entered: Arc<Notify>, release: Arc<Notify>, calls: Arc<AtomicU32>) -> impl ai_agent_sdk::Model {
    move |_: ModelRequest| {
        let n = calls.fetch_add(1, Ordering::SeqCst);
        let entered = entered.clone();
        let release = release.clone();
        stream::once(async move {
            if n == 0 {
                entered.notify_one();
                release.notified().await;
            }
            Ok(Chunk::text_end(0, format!("alpha {}", n + 1)))
        })
        .chain(stream::iter([Ok(Chunk::Finish(Finish::Stop))]))
    }
}

#[tokio::test(start_paused = true)]
async fn a_pending_wake_can_expire_without_interrupting_the_original_task() -> BatchTest {
    use ai_agent_sdk::team::{AgentTeamEvent, Delivery, Task, TeamOptions};
    use tokio::time::{Duration, timeout};
    let fixture: Value = serde_json::from_str(include_str!("../team_deadline_origin.json"))?;
    let row = fixture.get("wake").ok_or("missing wake")?;
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let cancelled = Arc::new(Notify::new());
    let calls = Arc::new(AtomicU32::new(0));
    let monitor = cancelled.clone();
    let lead = agent("lead")?
        .session()
        .model_provider("offline", task_lead(Arc::new(Mutex::new(None))));
    let model = held_model(entered.clone(), release.clone(), calls.clone());
    let worker = agent("worker")?.session().model_provider("offline", model);
    let mut options = TeamOptions::default();
    options.mailbox.operation_timeout_ms = Some(75);
    let events = Arc::new(Mutex::new(Vec::new()));
    let capture = events.clone();
    let team = Team::builder(lead, worker)
        .options(options)
        .on_event(move |event| {
            if matches!(event,AgentTeamEvent::MemberRunCancelled(name) if name=="alpha") {
                capture
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .push("member-run-cancelled");
                monitor.notify_one();
            }
            Ok(())
        })
        .open()?;
    let wait = Duration::from_secs(3);
    let first = team
        .spawn(Task {
            name: "alpha".into(),
            task: "a".into(),
            ..Task::default()
        })
        .await?;
    timeout(wait, entered.notified()).await?;
    let receipt = team.send_message(("lead", "alpha"), "Mail.", Delivery::Wake).await?;
    let result = timeout(wait, cancelled.notified()).await;
    let during = events.lock().map_err(|_| "events")?.clone();
    release.notify_one();
    let answer = timeout(wait, first.result()).await??;
    timeout(wait, team.when_quiet()).await??;
    team.close().await?;
    assert_eq!(row.get("during"), Some(&serde_json::json!(during)));
    result?;
    assert_eq!(
        row.get("events"),
        Some(&serde_json::json!(*events.lock().map_err(|_| "events")?))
    );
    assert_eq!(row.get("sent"), Some(&serde_json::json!(receipt.status)));
    assert_eq!(answer.text, "alpha 1");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    Ok(())
}

fn timed_model(immediate: bool, repeat: bool) -> impl ai_agent_sdk::Model {
    let index = AtomicU32::new(0);
    move |_: ModelRequest| {
        let n = index.fetch_add(1, Ordering::SeqCst);
        stream::once(async move {
            let ms = match (repeat, n) {
                (true, 0) => 210,
                (false, 0) | (true, 1) => 300,
                _ => 600,
            };
            if !immediate {
                tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
            }
            Ok(Chunk::text_end(0, format!("response {}", n + 1)))
        })
        .chain(stream::iter([Ok(Chunk::Finish(Finish::Stop))]))
    }
}

fn busy_team(target: &'static str, repeat: bool, events: Arc<Mutex<Vec<Value>>>) -> BatchTest<Team> {
    use ai_agent_sdk::team::{AgentTeamEvent, TeamOptions};
    let lead = agent("lead")?
        .session()
        .model_provider("offline", timed_model(false, repeat));
    let worker = agent("worker")?
        .session()
        .model_provider("offline", timed_model(target == "lead", repeat));
    let mut options = TeamOptions::default();
    options.mailbox.operation_timeout_ms = Some(700);
    let epoch = tokio::time::Instant::now();
    let team = Team::builder(lead, worker)
        .options(options)
        .on_event(move |event| {
            let kind = match event {
                AgentTeamEvent::MemberRunStart(name) if name == target => "member-run-start",
                AgentTeamEvent::MemberRunCancelled(name) if name == target => "member-run-cancelled",
                AgentTeamEvent::MemberRunError(name, ..) if name == target => "member-run-error",
                AgentTeamEvent::MemberRunEnd(name, ..) if name == target => "member-run-end",
                _ => return Ok(()),
            };
            let entry = serde_json::json!([kind, epoch.elapsed().as_millis()]);
            events.lock().unwrap_or_else(|error| error.into_inner()).push(entry);
            Ok(())
        })
        .open()?;
    Ok(team)
}

async fn busy_case(target: &'static str, repeat: bool) -> BatchTest<Value> {
    use ai_agent_sdk::team::{Delivery, Task};
    use tokio::time::{Duration, sleep};
    let events = Arc::new(Mutex::new(Vec::new()));
    let team = busy_team(target, repeat, events.clone())?;
    let worker = team
        .spawn(Task {
            name: "alpha".into(),
            task: "work".into(),
            ..Task::default()
        })
        .await?;
    if target == "lead" {
        worker.result().await?;
    }
    let send = async {
        sleep(Duration::from_millis(100)).await;
        let sender = if target == "lead" { "alpha" } else { "lead" };
        team.send((sender, target), "First.", Delivery::Wake).await?;
        if repeat {
            sleep(Duration::from_millis(300)).await;
            return team.send((sender, target), "Second.", Delivery::Wake).await;
        }
        Ok(())
    };
    if target == "lead" {
        let (answer, posted) = tokio::join!(team.run("hi"), send);
        posted?;
        if repeat {
            let fixture: Value = serde_json::from_str(include_str!("../team_deadline_busy.json"))?;
            let failure = answer.err().ok_or("missing wake failure")?;
            assert_eq!(
                fixture.pointer("/2/result"),
                Some(&serde_json::json!(format!("Error: {failure}")))
            );
        } else {
            assert_eq!(answer?.text, "response 1");
        }
    } else {
        send.await?;
        team.when_quiet().await?;
    }
    team.close().await?;
    let notices = events.lock().map_err(|_| "event log")?.clone();
    Ok(Value::Array(notices))
}

#[tokio::test(start_paused = true)]
async fn time_waiting_for_a_busy_member_counts_toward_the_running_wake() -> BatchTest {
    let fixture: Value = serde_json::from_str(include_str!("../team_deadline_busy.json"))?;
    for (target, repeat, path) in [
        ("alpha", false, "/4/events"),
        ("alpha", true, "/5/events"),
        ("lead", false, "/1/events"),
        ("lead", true, "/2/events"),
    ] {
        let events = tokio::time::timeout(std::time::Duration::from_secs(5), busy_case(target, repeat)).await??;
        assert_eq!(Some(&events), fixture.pointer(path), "{target}");
    }
    Ok(())
}
