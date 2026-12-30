//! Replay the collaboration API calls from a managed lead using only the public SDK.
use ai_agent_sdk::{
    Agent, Chunk, Content, Finish, ModelRequest, Team,
    team::{CollaborationOptions, TeamOptions},
};
use futures_util::stream;
use serde::Deserialize;
use serde_json::Value;
use std::sync::{Arc, Mutex};

#[derive(Deserialize)]
struct Scenario {
    kind: String,
    script: Vec<(String, Value)>,
    replies: Vec<String>,
    text: String,
    total: u32,
}

fn commands(request: &ModelRequest) -> Vec<String> {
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

async fn replay(row: Scenario) -> Result<(), Box<dyn std::error::Error>> {
    let lead = Agent::builder("lead")
        .model("offline", "gpt-6-luna")
        .instructions("Lead.")
        .compaction(None)
        .build()?;
    let replies = Arc::new(Mutex::new(Vec::new()));
    let observed = replies.clone();
    let session = lead.session().model_provider("offline", move |request: ModelRequest| {
        let values = commands(&request);
        let next = values.len();
        if let Ok(mut log) = observed.lock() {
            *log = values;
        }
        let chunks = match row.script.get(next) {
            Some((name, args)) => [
                Chunk::tool_call(0, format!("lead-{}", next + 1), name, args.clone()),
                Chunk::Finish(Finish::ToolCalls),
            ],
            None => [Chunk::text_end(0, "end"), Chunk::Finish(Finish::Stop)],
        };
        stream::iter(chunks.map(Ok))
    });
    let collaboration = CollaborationOptions {
        max_tasks: Some(if row.kind == "capacity" { 1 } else { 10 }),
        max_task_bytes: Some(if row.kind == "bytes" { 16 } else { 1024 }),
        ..Default::default()
    };
    let team = Team::from_lead(session)
        .options(TeamOptions {
            collaboration: Some(collaboration),
            ..TeamOptions::default()
        })
        .open()?;
    let answer = team.run("organize").await?;
    team.close().await?;
    assert_eq!(answer.text, row.text, "{}", row.kind);
    assert_eq!(answer.tool_calls, row.total, "{}", row.kind);
    assert_eq!(
        *replies.lock().map_err(|_| "missing replies")?,
        row.replies,
        "{}",
        row.kind
    );
    Ok(())
}

#[tokio::test]
async fn shared_claims_dependencies_and_revisions_match_the_team_board() -> Result<(), Box<dyn std::error::Error>> {
    let rows: Vec<Scenario> = serde_json::from_str(include_str!("team_board.json"))?;
    assert_eq!(rows.len(), 8);
    for row in rows {
        replay(row).await?;
    }
    Ok(())
}
