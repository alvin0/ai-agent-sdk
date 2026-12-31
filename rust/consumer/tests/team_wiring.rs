//! Public worker identities and lean wait receipts, recorded on TypeScript 0.1.19.
use ai_agent_sdk::{
    Agent, Chunk, Content, Finish, ModelRequest, Team, model_stream,
    team::{Task, TeamOptions},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Example {
    count: u32,
    delay: u32,
    dynamic: bool,
    read: bool,
    log: Vec<String>,
}

fn fixture() -> Result<Vec<Example>, serde_json::Error> {
    serde_json::from_str(include_str!("team_lean_results.json"))
}

#[tokio::test]
async fn worker_identity_survives_settlement_and_reacquisition() -> Test {
    let agent = Agent::builder("agent").model("offline", "gpt-6-luna").build()?;
    let session = || {
        agent.session().model_provider("offline", |_: ModelRequest| {
            model_stream([Chunk::text_end(0, "alpha result"), Chunk::Finish(Finish::Stop)])
        })
    };
    let team = Team::builder(session(), session()).open()?;
    let worker = team
        .spawn(Task {
            name: "alpha".into(),
            task: "read alpha".into(),
            conversation_id: Some("chat-alpha".into()),
            ..Default::default()
        })
        .await?;
    let result = worker.result().await?;
    let found = team.worker("alpha").await.ok_or("unavailable")?;
    let row = fixture()?
        .into_iter()
        .find(|r| r.count == 1 && r.read && !r.dynamic)
        .ok_or("missing case")?;
    let info: Value = serde_json::from_str(row.log.get(1).ok_or("missing read")?)?;
    assert_eq!(
        info.get("conversationId").and_then(Value::as_str),
        worker.conversation_id()
    );
    assert_eq!(found.conversation_id(), worker.conversation_id());
    assert_eq!(info.pointer("/result/text"), Some(&json!(result.text)));
    team.close().await?;
    Ok(())
}

fn replies(request: &ModelRequest) -> Vec<String> {
    request
        .messages
        .iter()
        .flat_map(|message| message.blocks())
        .filter_map(|block| {
            let Content::ToolResult { blocks, .. } = block else {
                return None;
            };
            Some(
                blocks
                    .iter()
                    .filter_map(|part| part.fields.get("text").and_then(Value::as_str))
                    .collect(),
            )
        })
        .collect()
}

#[tokio::test]
async fn immediate_reply_reaches_the_explicit_wait() -> Test {
    let agent = Agent::builder("agent").model("offline", "gpt-6-luna").build()?;
    let worker = agent.session().model_provider("offline", |_: ModelRequest| {
        model_stream([Chunk::text_end(0, "alpha result"), Chunk::Finish(Finish::Stop)])
    });
    let log = Arc::new(Mutex::new(Vec::new()));
    let observed = log.clone();
    let lead = agent.session().model_provider("offline", move |request: ModelRequest| {
        let output = replies(&request);
        let next = output.len();
        if let Ok(mut seen) = observed.lock() {
            *seen = output;
        }
        let (name, args) = match next {
            0 => ("spawn_agent", json!({"name":"alpha","task":"read alpha"})),
            1 => ("wait_agents", json!({"targets":["alpha"]})),
            _ => return model_stream([Chunk::text_end(0, "done"), Chunk::Finish(Finish::Stop)]),
        };
        model_stream([Chunk::tool_call(0, name, name, args), Chunk::Finish(Finish::ToolCalls)])
    });
    let team = Team::builder(lead, worker)
        .options(TeamOptions {
            progressive_tool_disclosure: Some(false),
            ..Default::default()
        })
        .open()?;
    team.run("work").await?;
    team.close().await?;
    let row = fixture()?
        .into_iter()
        .find(|r| r.count == 1 && r.delay == 0 && !r.read && !r.dynamic)
        .ok_or("missing case")?;
    assert_eq!(*log.lock().map_err(|_| "replies")?, row.log);
    Ok(())
}
