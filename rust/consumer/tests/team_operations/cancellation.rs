//! Abort while a session is busy and after one successful result.
use super::*;
use ai_agent_sdk::Content;
use futures_util::{StreamExt, stream};
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::{sync::Notify, time::sleep};

#[derive(Default)]
struct Pause {
    started: Notify,
    release: Notify,
    observer: Notify,
    delivered: Notify,
    events: Log,
    calls: AtomicUsize,
}

fn paused(gate: Arc<Pause>, pause_at: usize) -> Test<DefinedAgentTeamMember> {
    let session = agent("worker")?
        .session()
        .model_provider("offline", move |_: ModelRequest| {
            let n = gate.calls.fetch_add(1, Ordering::Relaxed);
            let gate = gate.clone();
            stream::once(async move {
                if n == pause_at {
                    gate.started.notify_one();
                    gate.release.notified().await;
                }
                stream::iter(text(if n == 0 { "first" } else { "second" }).into_iter().map(Ok))
            })
            .flatten()
        });
    Ok(DefinedAgentTeamMember::new(session)
        .description("reader")
        .conversation_id("worker-chat"))
}

fn text(value: &str) -> Vec<Chunk> {
    vec![
        Chunk::text_start(0),
        Chunk::delta(0, value.to_owned()),
        Chunk::text_end(0, value.to_owned()),
        Chunk::usage(5, 2),
        Chunk::Finish(Finish::Stop),
    ]
}

impl Pause {
    async fn deliver(self: Arc<Self>, observe: bool, event: ai_agent_sdk::Event) -> Result<(), Error> {
        if observe && event.kind() == "agent-end" {
            self.observer.notify_one();
            self.delivered.notified().await;
        }
        Ok(())
    }
    fn open(self: &Arc<Self>, ms: u32, observe: bool) -> Test<AgentTeam> {
        let mut options = AgentTeamOptions::default();
        options.mailbox.operation_timeout_ms = Some(ms);
        let events = self.events.clone();
        let delivery = self.clone();
        Ok(AgentTeam::builder("desk")
            .options(options)
            .on_event(move |event| capture(&events, event, false))
            .on_agent_event(move |_, event| delivery.clone().deliver(observe, event))
            .open()?)
    }
    async fn state(&self, team: &AgentTeam) -> Test<Value> {
        let roster = roster(team).await?;
        let log = self.events.lock().map_err(|_| "log")?;
        let events = log
            .iter()
            .filter_map(Value::as_str)
            .filter(|e| e.starts_with("member-run-"))
            .collect::<Vec<_>>();
        Ok(json!({"roster":roster,"events":events}))
    }
}

async fn queued(manual: bool) -> Test<Value> {
    let gate = Arc::new(Pause::default());
    let team = gate.open(if manual { 5000 } else { 100 }, false)?;
    let group = team
        .define([member("lead", Log::default())?, paused(gate.clone(), 0)?])
        .open()
        .await?;
    let port = group.session("worker")?;
    let running = tokio::spawn(async move { port.run("direct").await });
    gate.started.notified().await;
    team.followup("lead", "worker", "queued").await?;
    tokio::task::yield_now().await;
    if manual {
        tokio::time::timeout(Duration::from_secs(2), team.cancel("worker")).await??;
    } else {
        sleep(Duration::from_millis(260)).await;
    }
    let before = gate.state(&team).await?;
    gate.release.notify_one();
    running.await??;
    team.when_idle("worker").await?;
    let mut result = gate.state(&team).await?;
    result.as_object_mut().ok_or("state")?.insert("before".into(), before);
    team.close().await?;
    Ok(result)
}

#[tokio::test]
async fn cancel_only_the_queued_wake() -> Test {
    assert_eq!(queued(true).await?, fixture("queued")?);
    Ok(())
}

#[tokio::test]
async fn queue_time_counts_towards_the_operation_deadline() -> Test {
    assert_eq!(queued(false).await?, fixture("expired")?);
    Ok(())
}

#[tokio::test]
async fn a_later_wake_shares_the_deadline_of_the_first() -> Test {
    let gate = Arc::new(Pause::default());
    let team = gate.open(400, true)?;
    team.define([member("lead", Log::default())?, paused(gate.clone(), 1)?])
        .open()
        .await?;
    team.followup("lead", "worker", "one").await?;
    gate.observer.notified().await;
    team.followup("lead", "worker", "two").await?;
    sleep(Duration::from_millis(260)).await;
    gate.delivered.notify_one();
    tokio::time::timeout(Duration::from_secs(2), gate.started.notified()).await?;
    sleep(Duration::from_millis(250)).await;
    gate.release.notify_one();
    gate.delivered.notify_one();
    team.when_idle("worker").await?;
    assert_eq!(gate.state(&team).await?, fixture("repeated")?);
    team.close().await?;
    Ok(())
}

fn lead(results: Log) -> Test<DefinedAgentTeamMember> {
    let calls = AtomicUsize::new(0);
    let session = agent("lead")?
        .session()
        .model_provider("offline", move |r: ModelRequest| {
            let tool = |name: &str, args| vec![Chunk::tool_call(0, name, name, args), Chunk::Finish(Finish::ToolCalls)];
            let reply = match calls.fetch_add(1, Ordering::Relaxed) {
                0 => tool("wait_agents", json!({"targets":["worker"]})),
                1 => tool("get_agent_result", json!({"target":"worker"})),
                _ => {
                    for block in r.messages.iter().flat_map(|m| m.blocks()) {
                        collect(&results, block);
                    }
                    text("ok")
                }
            };
            stream::iter(reply.into_iter().map(Ok))
        });
    Ok(DefinedAgentTeamMember::new(session))
}

fn collect(results: &Log, block: Content<'_>) {
    let Content::ToolResult { blocks, .. } = block else {
        return;
    };
    for line in blocks.iter().filter_map(|part| part.fields.get("text")?.as_str()) {
        let mut value: Value = serde_json::from_str(line).unwrap_or_else(|_| json!(line));
        if let Some(ms) = value.get_mut("waitedMs") {
            *ms = json!(ms.as_f64().is_some_and(|n| n >= 0.0));
        }
        record(results, value);
    }
}

#[tokio::test]
async fn wait_and_result_page_retain_the_previous_answer_after_cancellation() -> Test {
    let gate = Arc::new(Pause::default());
    let team = AgentTeam::new("desk")?;
    let log = Log::default();
    let group = team
        .define([lead(log.clone())?, paused(gate.clone(), 1)?])
        .open()
        .await?;
    team.followup("lead", "worker", "one").await?;
    team.when_idle("worker").await?;
    team.followup("lead", "worker", "two").await?;
    gate.started.notified().await;
    team.cancel("worker").await?;
    group.run("lead", "report").await?;
    let status = roster(&team).await?;
    team.close().await?;
    let tools = log.lock().map_err(|_| "log")?;
    assert_eq!(json!({"roster":status,"tools":*tools}), fixture("retained")?);
    Ok(())
}
