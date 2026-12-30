//! A member bills its own summary provider, including work interrupted by team close.
use ai_agent_sdk::{
    Agent, Chunk, Compaction, Error, Finish, ModelRequest, SessionBuilder, Team,
    team::{Delivery, Task},
};
use futures_util::{StreamExt, stream};
use serde::Deserialize;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Case {
    member: String,
    trigger: String,
    routes: Vec<String>,
    calls: u64,
    total: u64,
}

fn answer(text: &str) -> Vec<Result<Chunk, Error>> {
    vec![
        Ok(Chunk::text_start(0)),
        Ok(Chunk::delta(0, text)),
        Ok(Chunk::text_end(0, text)),
        Ok(Chunk::usage(5, 2)),
        Ok(Chunk::Finish(Finish::Stop)),
    ]
}

fn member(id: &str, overflow: bool) -> Result<SessionBuilder, Error> {
    let calls = AtomicUsize::new(0);
    let agent = Agent::builder(id)
        .model("p", "gpt-6-luna")
        .instructions("Work.")
        .context_window(if overflow { 100_000 } else { 5_000 })
        .compaction(Some(Compaction {
            retain_tokens: Some(20),
            summarization_provider: Some("summary".into()),
            summarization_model: Some("abridge".into()),
            ..Default::default()
        }))
        .build()?;
    Ok(agent.session().model_provider("p", move |_: ModelRequest| {
        stream::iter(match calls.fetch_add(1, Ordering::SeqCst) {
            0 => answer(&"one two three four five six seven eight nine ten ".repeat(500)),
            1 if overflow => vec![Err(Error::model("CONTEXT_WINDOW_EXCEEDED", "context full"))],
            _ => answer("ok"),
        })
    }))
}

fn task() -> Task {
    Task {
        name: "alpha".into(),
        task: "read".into(),
        ..Task::default()
    }
}

async fn run_twice(team: &Team, member: &str) -> Result<ai_agent_sdk::Response, Error> {
    if member == "lead" {
        team.run("read").await?;
        return team.run("again").await;
    }
    let worker = team.spawn(task()).await?;
    worker.result().await?;
    worker.send("again", Delivery::Wake).await?;
    worker.result().await
}

async fn compare(case: Case) -> Test {
    let routes = Arc::new(Mutex::new(Vec::new()));
    let setup = |id: &str| -> Result<SessionBuilder, Error> {
        let observed = routes.clone();
        Ok(
            member(id, case.trigger == "overflow")?.model_provider("summary", move |request: ModelRequest| {
                observed.lock().unwrap_or_else(|e| e.into_inner()).push(request.model);
                stream::iter(answer("brief"))
            }),
        )
    };
    let team = Team::builder(setup("lead")?, setup("worker")?).open()?;
    let response = run_twice(&team, &case.member).await?;
    assert_eq!(response.text, "ok");
    let usage = team
        .usage()
        .await
        .into_iter()
        .find(|row| row.name == case.member)
        .ok_or("missing member")?;
    assert_eq!(usage.usage.total_tokens, Some(case.total));
    assert_eq!(usage.model_calls, case.calls);
    assert_eq!(response.report.usage.total_tokens, Some(14));
    assert_eq!(*routes.lock().map_err(|_| "lock")?, case.routes);
    team.close().await?;
    assert_eq!(team.total_usage().await.usage.total_tokens, Some(case.total));
    Ok(())
}

#[tokio::test]
async fn members_recover_under_pressure_and_after_overflow() -> Test {
    for case in serde_json::from_str::<Vec<Case>>(include_str!("team-maintenance.json"))? {
        tokio::time::timeout(Duration::from_secs(5), compare(case)).await??;
    }
    Ok(())
}

#[tokio::test]
async fn closing_joins_the_summary_stream_and_bills_progress() -> Test {
    for close in [true, false] {
        interrupt(close).await?;
    }
    Ok(())
}

async fn interrupt(close: bool) -> Test {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let worker = member("worker", false)?.model_provider("summary", move |request: ModelRequest| {
        let sender = tx.clone();
        stream::iter([Ok(Chunk::usage(3, 2))]).chain(stream::once(async move {
            let living = Arc::new(());
            sender
                .send((request.cancel, Arc::downgrade(&living)))
                .map_err(|_| Error::host("closed"))?;
            std::future::pending().await
        }))
    });
    let lead = member("lead", false)?.model_provider("summary", |_: ModelRequest| stream::iter(answer("brief")));
    let team = Team::builder(lead, worker).open()?;
    let worker = team.spawn(task()).await?;
    worker.result().await?;
    worker.send("again", Delivery::Wake).await?;
    let (signal, live) = tokio::time::timeout(Duration::from_secs(3), rx.recv())
        .await?
        .ok_or("missing signal")?;
    if close {
        tokio::time::timeout(Duration::from_secs(2), team.close()).await??;
        assert_eq!(team.total_usage().await.usage.total_tokens, Some(12));
    } else {
        drop(team);
        tokio::time::timeout(Duration::from_secs(2), async {
            while live.upgrade().is_some() {
                tokio::task::yield_now().await;
            }
        })
        .await?;
    }
    assert!(live.upgrade().is_none());
    assert!(signal.reason().is_some());
    Ok(())
}
