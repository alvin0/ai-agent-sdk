//! A busy run may read the new input itself. Only an unanswered wake warrants another run.
use ai_agent_sdk::{
    Agent, Chunk, Content, Error, Finish, ModelRequest,
    team::{AgentTeam, DefinedAgentTeamMember},
};
use futures_util::{StreamExt, stream};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::Notify;
use tokio::time::timeout;

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[derive(Default)]
struct Gate {
    entered: Notify,
    release: Notify,
    calls: Mutex<Vec<bool>>,
    results: Mutex<Vec<String>>,
}

fn blocks(request: &ModelRequest) -> impl Iterator<Item = String> {
    request
        .messages
        .iter()
        .flat_map(|row| row.blocks())
        .flat_map(|block| match block {
            Content::ToolResult { blocks, .. } => blocks
                .iter()
                .filter_map(|part| part.fields.get("text")?.as_str().map(str::to_owned))
                .collect(),
            _ => Vec::new(),
        })
}

fn clean(input: &str) -> String {
    let key = "\"waitedMs\": ";
    if let Some((head, after)) = input.split_once(key) {
        let rest = after.trim_start_matches(|c: char| c.is_ascii_digit());
        format!("{head}{key}0{rest}")
    } else {
        input.to_owned()
    }
}

fn answer(text: &str) -> Vec<Chunk> {
    vec![Chunk::text_end(0, text), Chunk::Finish(Finish::Stop)]
}
fn command(id: &str, name: &str, args: Value) -> Vec<Chunk> {
    vec![Chunk::tool_call(0, id, name, args), Chunk::Finish(Finish::ToolCalls)]
}

fn setup(id: &str) -> Result<Agent, Error> {
    Agent::builder(id)
        .model("offline", "gpt-6-luna")
        .mode(ai_agent_sdk::AgentMode::Basic)
        .instructions("read")
        .compaction(None)
        .build()
}

fn author(wake: bool, gate: Arc<Gate>) -> Test<DefinedAgentTeamMember> {
    let count = std::sync::atomic::AtomicUsize::new(0);
    let builder = setup("author")?
        .session()
        .model_provider("offline", move |request: ModelRequest| {
            let n = count.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + if wake { 0 } else { 2 };
            if let Ok(mut results) = gate.results.lock() {
                if n == 4 {
                    results.extend(blocks(&request).last().map(|s| clean(&s)));
                }
                if n == 7 {
                    let row = blocks(&request).map(|s| clean(&s)).collect::<Vec<_>>();
                    results.extend(row.into_iter().rev().take(2).rev());
                }
            }
            let chunks = match n {
                0 => command("first", "followup_task", json!({"target":"reader","message":"begin"})),
                2 => command(
                    "second",
                    "followup_task",
                    json!({"target":"reader","message":"late mail"}),
                ),
                3 => command("list", "list_agents", json!({})),
                5 => command("wait", "wait_agents", json!({"targets":["reader"]})),
                6 => command("get", "get_agent_result", json!({"target":"reader"})),
                _ => answer("ok"),
            };
            stream::iter(chunks.into_iter().map(Ok))
        });
    Ok(DefinedAgentTeamMember::new(builder).conversation_id("author-chat"))
}

fn reader(mode: &'static str, gate: Arc<Gate>) -> Test<DefinedAgentTeamMember> {
    let builder = setup("reader")?
        .session()
        .model_provider("offline", move |request: ModelRequest| {
            let has_mail = request
                .messages
                .iter()
                .flat_map(|row| row.blocks())
                .any(|b| matches!(b,Content::Text(text) if text.contains("late mail")));
            let n = gate.calls.lock().map_or(0, |mut log| {
                log.push(has_mail);
                log.len()
            });
            let gate = gate.clone();
            stream::once(async move {
                if n == 1 {
                    gate.entered.notify_one();
                    gate.release.notified().await;
                }
                let chunks = match (n, mode) {
                    (1, "covered" | "failed") => command("list", "list_agents", json!({})),
                    (1, _) => answer("initial"),
                    (2, "failed") => return stream::iter(vec![Err(Error::model("INVALID_REQUEST", "failed"))]),
                    (2, _) => answer("read"),
                    _ => answer("ok"),
                };
                stream::iter(chunks.into_iter().map(Ok).collect::<Vec<_>>())
            })
            .flatten()
        });
    Ok(DefinedAgentTeamMember::new(builder).conversation_id("reader-chat"))
}

async fn sample(mode: &'static str) -> Test<Value> {
    let gate = Arc::new(Gate::default());
    let team = AgentTeam::new("desk")?;
    let group = team
        .define([author(mode == "wake", gate.clone())?, reader(mode, gate.clone())?])
        .open()
        .await?;
    let direct = if mode == "wake" {
        group.run("author", "wake").await?;
        None
    } else {
        let session = group.session("reader")?;
        Some(tokio::spawn(async move { session.run("begin").await }))
    };
    gate.entered.notified().await;
    let busy = match timeout(Duration::from_millis(200), group.run("reader", "collision")).await {
        Err(_) => "stalled".into(),
        Ok(Ok(_)) => "accepted".into(),
        Ok(Err(error)) => error.to_string(),
    };
    group.run("author", "send").await?;
    gate.release.notify_one();
    if let Some(handle) = direct {
        let result = handle.await?;
        if mode == "failed" {
            assert!(matches!(&result,Err(Error::Model{code,..}) if code=="INVALID_REQUEST"));
        } else {
            result?;
        }
    }
    group.run("author", "fetch").await?;
    team.close().await?;
    let log = gate.results.lock().map_err(|_| "results")?;
    let [listing, wait, get] = log.as_slice() else {
        return Err("missing team receipts".into());
    };
    let calls = gate.calls.lock().map_err(|_| "calls")?;
    Ok(json!({"busy":busy,"calls":*calls,"listing":listing,"results":[wait,get]}))
}

#[tokio::test]
async fn a_busy_run_cannot_hide_late_input_or_lose_a_covered_result() -> Test {
    let expected: Value = serde_json::from_str(include_str!("team_wakes.json"))?;
    let mut observed = serde_json::Map::new();
    for mode in ["direct", "wake", "covered", "failed"] {
        let actual = timeout(Duration::from_secs(5), sample(mode)).await??;
        observed.insert(mode.into(), actual);
    }
    for mode in ["covered", "direct", "wake", "failed"] {
        assert_eq!(observed.get(mode), expected.get(mode), "{mode}");
    }
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn close_has_one_deadline_even_when_the_session_owner_stops_polling() -> Test {
    let team = AgentTeam::new("desk")?;
    let gate = Arc::new(Gate::default());
    let group = team.define([reader("direct", gate.clone())?]).open().await?;
    let pending = group.run("reader", "read");
    tokio::pin!(pending);
    tokio::select! {
        _=gate.entered.notified()=>(),
        _=&mut pending=>return Err("run completed before signal".into()),
    }
    let failure = timeout(Duration::from_secs(31), team.close())
        .await?
        .err()
        .ok_or("timeout required")?;
    let Error::TeamTimeout { code, message, .. } = failure else {
        return Err(failure.into());
    };
    assert_eq!(code, "TEAM_DISPOSE_TIMEOUT");
    assert_eq!(message, "A2A team 'desk' did not dispose within 30000ms");
    Ok(())
}
