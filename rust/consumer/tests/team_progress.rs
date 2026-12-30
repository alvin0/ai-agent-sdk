//! Team progress and bounded observer delivery against the 0.1.19 timeline.
use ai_agent_sdk::{Agent, Chunk, Error, Finish, ModelRequest, Team, team::Task};
use futures_util::stream;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
use ai_agent_sdk::{
    Event, model_stream,
    team::{AgentTeamEvent, TeamProgressOptions},
};
use futures_util::StreamExt;
use std::{
    sync::{Arc, Mutex, atomic::AtomicU32},
    time::Duration,
};
use tokio::sync::Notify;

#[derive(Default)]
struct Observations {
    reports: Vec<Value>,
    events: Vec<String>,
    agents: Vec<String>,
    workers: Vec<String>,
}

fn observation(event: &AgentTeamEvent) -> Option<String> {
    match event {
        AgentTeamEvent::MemberAttached(member) => Some(format!("member-attached {}", member.name)),
        AgentTeamEvent::MessageAccepted(message) => Some(format!("message-accepted {}", message.target)),
        AgentTeamEvent::MemberRunStart(member) => Some(format!("member-run-start {member}")),
        AgentTeamEvent::MemberRunEnd(member, _) => Some(format!("member-run-end {member}")),
        AgentTeamEvent::MemberRunError(member, _) => Some(format!("member-run-error {member}")),
        AgentTeamEvent::MemberRunCancelled(member) => Some(format!("member-run-cancelled {member}")),
        AgentTeamEvent::TeamDisposed(_) => Some("team-disposed".into()),
        _ => None,
    }
}

impl Observations {
    fn record(&mut self, event: &AgentTeamEvent, fail: bool) -> Result<(), Error> {
        let AgentTeamEvent::Progress(event) = event else {
            if let Some(label) = observation(event) {
                self.events.push(label);
            }
            return Ok(());
        };
        assert!(event.text.contains("alpha"));
        let members: Vec<_> = event
            .members
            .iter()
            .map(|row| {
                let view = &row.snapshot;
                json!({"name":view.name,"role":view.role,"status":view.status,"toolCalls":row.tool_calls})
            })
            .collect();
        let mut row = json!({"phase":event.phase, "reportsSent":event.reports_sent,
            "targets":event.targets,"members":members});
        if let Some(reason) = event.reason
            && let Some(map) = row.as_object_mut()
        {
            map.insert("end".into(), json!(reason));
        }
        self.reports.push(row);
        if fail { Err(Error::host("sink closed")) } else { Ok(()) }
    }
}

fn limits(reason: &str) -> TeamProgressOptions {
    TeamProgressOptions {
        min_interval_ms: 10,
        max_interval_ms: 100,
        max_reports: if reason == "max-reports" { 1 } else { 3 },
        max_duration_ms: if reason == "max-duration" { 5 } else { 1000 },
        stalled_intervals: 1,
        stall_floor_ms: 500,
        max_consecutive_failures: 1,
    }
}

fn lead_reply(i: u32) -> [Chunk; 2] {
    let tool = |name: &str, args: Value| [Chunk::tool_call(0, name, name, args), Chunk::Finish(Finish::ToolCalls)];
    match i {
        0 => tool("spawn_agent", json!({"name":"alpha","task":"wait"})),
        1 => tool("progress_updates", json!({"interval_ms":20})),
        2 => [Chunk::text_end(0, "Waiting."), Chunk::Finish(Finish::Stop)],
        _ => [Chunk::text_end(0, "Reviewed."), Chunk::Finish(Finish::Stop)],
    }
}

fn reporting_team(reason: &str, gate: Arc<Notify>, log: &Arc<Mutex<Observations>>) -> Test<Team> {
    let agent = Agent::builder("lead")
        .model("offline", "gpt-6-luna")
        .compaction(None)
        .build()?;
    let next = AtomicU32::new(0);
    let lead = agent.session().model_provider("offline", move |_: ModelRequest| {
        model_stream(lead_reply(next.fetch_add(1, Ordering::SeqCst)))
    });
    let worker = agent.session().model_provider("offline", move |_: ModelRequest| {
        let gate = gate.clone();
        stream::once(async move { gate.notified().await })
            .flat_map(|()| model_stream([Chunk::text_end(0, "Done."), Chunk::Finish(Finish::Stop)]))
    });
    let fail = reason == "delivery-failed";
    let reports = log.clone();
    let workers = log.clone();
    let agents = log.clone();
    Ok(Team::builder(lead, worker)
        .progress_updates(limits(reason))
        .on_event(move |event| reports.lock().unwrap_or_else(|e| e.into_inner()).record(event, fail))
        .on_agent_event(move |member, event| {
            if matches!(event, Event::AgentEnd) {
                agents.lock().unwrap_or_else(|e| e.into_inner()).agents.push(member);
            }
            std::future::ready(Ok(()))
        })
        .on_worker_event(move |member, event| {
            if matches!(event, Event::AgentEnd) {
                workers.lock().unwrap_or_else(|e| e.into_inner()).workers.push(member);
            }
            std::future::ready(Ok(()))
        })
        .open()?)
}

async fn progress(reason: &str) -> Test<Value> {
    let gate = Arc::new(Notify::new());
    let log = Arc::new(Mutex::new(Observations::default()));
    let team = reporting_team(reason, gate.clone(), &log)?;
    let drive = async {
        for _ in 0..1000 {
            let state = team.progress_updates().await?;
            if state.active
                && team
                    .snapshot()
                    .await?
                    .members
                    .first()
                    .is_some_and(|row| row.active_runs == 0)
            {
                finish_schedule(&team, reason).await?;
                gate.notify_one();
                return Ok(state);
            }
            tokio::task::yield_now().await;
        }
        Err(Error::host("lead did not yield with an active progress schedule"))
    };
    let (_, state) = tokio::try_join!(team.run("Spawn and report progress"), drive)?;
    let end = team.progress_updates().await?;
    let events = log.lock().unwrap_or_else(|e| e.into_inner()).events.clone();
    team.close().await?;
    let log = log.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(log.events.last().map(String::as_str), Some("team-disposed"));
    Ok(
        json!({"reason":reason, "events":events,"intervalMs":state.interval_ms.map(|ms|Duration::from_secs_f64(ms / 1000.0).as_millis()),"targets":state.targets,
        "active":end.active,"reportsSent":end.reports_sent,"end":end.reason,
        "reports":log.reports,"agents":log.agents,"workers":log.workers}),
    )
}

#[tokio::test(start_paused = true)]
async fn progress_limits_delivery_and_stop_match_typescript() -> Test {
    let data: Value = serde_json::from_str(include_str!("team_snapshot.json"))?;
    for expected in data.get("progress").and_then(Value::as_array).ok_or("progress")? {
        let reason = expected.get("reason").and_then(Value::as_str).ok_or("reason")?;
        let actual = tokio::time::timeout(Duration::from_secs(5), progress(reason)).await??;
        assert_eq!(&actual, expected);
    }
    Ok(())
}

#[test]
fn runtime_event_hides_failures_and_maps_cancellation_to_end() -> Test {
    use ai_agent_sdk::team::RuntimeAgentTeamEvent;
    let failed = AgentTeamEvent::MemberRunError("lead".into(), "private failure".into());
    let Some(RuntimeAgentTeamEvent::MemberRunError("lead", failure)) = failed.runtime() else {
        return Err("missing operation failure".into());
    };
    assert_eq!(failure.code, "TEAM_MEMBER_RUN_FAILED");
    assert_eq!(failure.stage, "team-operation");
    assert_eq!(failure.message, "Runtime team member operation failed");
    assert_eq!(failure.possibly_billed_attempts_without_usage, 0);
    let cancelled = AgentTeamEvent::MemberRunCancelled("lead".into());
    assert!(matches!(
        cancelled.runtime(),
        Some(RuntimeAgentTeamEvent::MemberRunEnd("lead"))
    ));
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn worker_observer_cannot_block_completion() -> Test {
    let agent = Agent::builder("lead")
        .model("offline", "gpt-6-luna")
        .compaction(None)
        .build()?;
    let session = agent.session().model_provider("offline", |_: ModelRequest| {
        model_stream([Chunk::text_end(0, "Done."), Chunk::Finish(Finish::Stop)])
    });
    let seen = Arc::new(AtomicBool::new(false));
    let child = seen.clone();
    let team = Team::from_lead(session)
        .observer_timeout(Duration::from_millis(10))
        .on_worker_event(move |_, event| {
            if matches!(event, Event::AgentEnd) {
                child.store(true, Ordering::SeqCst);
            }
            std::future::pending()
        })
        .open()?;
    let worker = team
        .spawn(Task {
            name: "alpha".into(),
            task: "wait".into(),
            ..Task::default()
        })
        .await?;
    let result = tokio::time::timeout(Duration::from_secs(1), worker.result()).await??;
    assert_eq!(result.text, "Done.");
    assert!(seen.load(Ordering::SeqCst));
    team.close().await?;
    Ok(())
}

#[tokio::test]
async fn scheduler_rejects_invalid_progress_and_observer_limits() -> Test {
    let agent = Agent::builder("lead").model("offline", "gpt-6-luna").build()?;
    let new_team = || {
        Team::from_lead(agent.session().model_provider("offline", |_: ModelRequest| {
            model_stream([Chunk::text_end(0, "unused"), Chunk::Finish(Finish::Stop)])
        }))
    };
    let defaults = TeamProgressOptions::default();
    for invalid in [
        TeamProgressOptions {
            min_interval_ms: 0,
            ..defaults
        },
        TeamProgressOptions {
            max_interval_ms: 1,
            ..defaults
        },
        TeamProgressOptions {
            max_duration_ms: 0,
            ..defaults
        },
        TeamProgressOptions {
            max_reports: u32::MAX,
            ..defaults
        },
        TeamProgressOptions {
            stalled_intervals: 0,
            ..defaults
        },
        TeamProgressOptions {
            stall_floor_ms: 0,
            ..defaults
        },
        TeamProgressOptions {
            max_consecutive_failures: 0,
            ..defaults
        },
    ] {
        let error = new_team()
            .progress_updates(invalid)
            .open()
            .err()
            .ok_or("invalid schedule accepted")?;
        assert!(matches!(error,Error::Tool{code,..} if code=="TEAM_PROGRESS_LIMITS"));
    }
    assert!(matches!(
        new_team().observer_timeout(Duration::ZERO).open(),
        Err(Error::Config { .. })
    ));
    Ok(())
}

async fn finish_schedule(team: &Team, reason: &str) -> Result<(), Error> {
    if reason == "host" {
        team.stop_progress_updates().await?;
    } else if reason != "settled" {
        tokio::time::advance(Duration::from_millis(30)).await;
        for _ in 0..100 {
            if !team.progress_updates().await?.active {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        return Err(Error::host("progress did not stop"));
    }
    Ok(())
}

async fn close_observer(cancel: bool) -> Test<Value> {
    let agent = Agent::builder("lead")
        .model("offline", "gpt-6-luna")
        .compaction(None)
        .build()?;
    let ready = Arc::new(Notify::new());
    let model = ready.clone();
    let session = agent.session().model_provider("offline", move |_: ModelRequest| {
        if cancel {
            model.notify_one();
        }
        stream::once(async move {
            if cancel {
                std::future::pending::<()>().await
            }
        })
        .flat_map(|()| model_stream([Chunk::text_end(0, "Done."), Chunk::Finish(Finish::Stop)]))
    });
    let observed = ready.clone();
    let entries = Arc::new(Mutex::new(Vec::new()));
    let output = entries.clone();
    let team = Team::from_lead(session)
        .observer_timeout(Duration::from_millis(40))
        .on_worker_event(move |_, event| {
            let end = matches!(event, Event::AgentEnd);
            if end {
                output.lock().unwrap_or_else(|e| e.into_inner()).push("end");
                observed.notify_one();
            }
            async move {
                if end {
                    std::future::pending::<()>().await
                }
                Ok(())
            }
        })
        .open()?;
    let _worker = team
        .spawn(Task {
            name: "alpha".into(),
            task: "send".into(),
            ..Task::default()
        })
        .await?;
    tokio::time::timeout(Duration::from_secs(1), ready.notified()).await?;
    let close = async {
        team.close().await?;
        entries.lock().map_err(|_| "log")?.push("disposed");
        Test::Ok(())
    };
    tokio::pin!(close);
    let early = tokio::time::timeout(Duration::from_millis(5), &mut close).await;
    let at_start = entries.lock().map_err(|_| "log")?.clone();
    match early {
        Ok(result) => result?,
        Err(_) => tokio::time::timeout(Duration::from_millis(50), close).await??,
    }
    let at_end = entries.lock().map_err(|_| "log")?.clone();
    Ok(json!({"cancel":cancel,"early":at_start,"late":at_end}))
}

#[tokio::test(start_paused = true)]
async fn disposal_drains_new_worker_observations_within_the_deadline() -> Test {
    let reference: Vec<Value> = serde_json::from_str(include_str!("team_observer_close.json"))?;
    for row in reference {
        let cancel = row.get("cancel").and_then(Value::as_bool).ok_or("cancel")?;
        let actual = close_observer(cancel).await?;
        for field in ["early", "late"] {
            assert_eq!(actual.get(field), row.get(field), "cancel={cancel}")
        }
    }
    Ok(())
}
