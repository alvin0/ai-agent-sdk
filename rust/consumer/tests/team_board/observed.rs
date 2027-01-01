//! An interrupt can replace queued work but cannot revoke a delivered model answer.
use super::{Agent, Arc, BatchTest, Chunk, Finish, ModelRequest, Team, Value, commands, stream};
use futures_util::StreamExt;
use serde_json::json;
use std::{
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};
use tokio::{
    sync::Notify,
    time::{Instant, sleep, timeout},
};

fn lead(interrupt: bool, observed: Arc<Notify>) -> impl ai_agent_sdk::Model {
    move |request: ModelRequest| {
        let replies = commands(&request);
        let wait = observed.clone();
        stream::once(async move {
            let call = command(replies.len(), wait, interrupt).await;
            let chunks = match call {
                Some((name, args)) => [Chunk::tool_call(0, name, name, args), Chunk::Finish(Finish::ToolCalls)],
                None => [
                    Chunk::text_end(0, replies.last().cloned().unwrap_or_default()),
                    Chunk::Finish(Finish::Stop),
                ],
            };
            stream::iter(chunks.map(Ok))
        })
        .flatten()
    }
}

async fn followup(interrupt: bool) -> BatchTest<(String, Duration)> {
    let observed = Arc::new(Notify::new());
    let agent = Agent::builder("lead")
        .model("offline", "gpt-6-luna")
        .compaction(None)
        .build()?;
    let session = agent
        .session()
        .model_provider("offline", lead(interrupt, observed.clone()));
    let count = AtomicU32::new(1);
    let worker = agent.session().model_provider("offline", move |_: ModelRequest| {
        let index = count.fetch_add(1, Ordering::SeqCst);
        ai_agent_sdk::model_stream([Chunk::delta(0, format!("alpha {index}")), Chunk::Finish(Finish::Stop)])
    });
    let team = Team::builder(session, worker)
        .on_worker_event(move |_, event| hold(event, observed.clone()))
        .open()?;
    let start = Instant::now();
    let answer = timeout(Duration::from_secs(5), team.run("go")).await??;
    let elapsed = start.elapsed();
    team.close().await?;
    Ok((answer.text, elapsed))
}

#[tokio::test(start_paused = true)]
async fn interrupt_during_worker_observation_preserves_the_finished_answer() -> BatchTest {
    let rows: Vec<Value> = serde_json::from_str(include_str!("../team_observer_followup.json"))?;
    for row in rows {
        let interrupt = row.get("interrupt").and_then(Value::as_bool).ok_or("interrupt")?;
        let (result, elapsed) = followup(interrupt).await?;
        let answer = row.pointer("/lead/3").and_then(Value::as_str).ok_or("wait result")?;
        assert_eq!(answer, format!("lead 4: = {result}"), "interrupt={interrupt}");
        assert_eq!(row.pointer("/times/3/1"), Some(&json!(elapsed.as_millis())));
    }
    Ok(())
}

async fn hold(event: ai_agent_sdk::Event, observed: Arc<Notify>) -> Result<(), ai_agent_sdk::Error> {
    if matches!(event, ai_agent_sdk::Event::AgentEnd) {
        observed.notify_one();
        sleep(Duration::from_millis(500)).await;
    }
    Ok(())
}

async fn command(index: usize, wait: Arc<Notify>, interrupt: bool) -> Option<(&'static str, Value)> {
    match index {
        0 => Some(("spawn_agent", json!({"name":"alpha","task":"first"}))),
        1 => {
            wait.notified().await;
            Some((
                "send_input",
                json!({"target":"alpha","message":"next","interrupt":interrupt}),
            ))
        }
        2 => Some(("wait_agents", json!({"targets":["alpha"]}))),
        _ => None,
    }
}
