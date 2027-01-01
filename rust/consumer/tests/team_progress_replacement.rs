//! Replay a progress request while the target is still running.
use ai_agent_sdk::team::{AgentTeamEvent, TeamOptions};
use ai_agent_sdk::{Agent, Chunk, Content, Error, Finish, ModelRequest, Team, model_stream};
use futures_util::{StreamExt, stream};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU32, Ordering},
};
use tokio::sync::Notify;
type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Replacement {
    input: Value,
    progress: Vec<Value>,
    seen: Vec<String>,
    text: String,
}

#[derive(Default)]
struct Record {
    notices: Vec<Value>,
    replies: Vec<String>,
}

fn last_reply(request: &ModelRequest) -> Option<String> {
    let result = request
        .messages
        .iter()
        .rev()
        .flat_map(|message| message.blocks())
        .find_map(|block| {
            if let Content::ToolResult { blocks, .. } = block {
                Some(blocks)
            } else {
                None
            }
        })?;
    let content: String = result
        .iter()
        .filter_map(|part| part.fields.get("text").and_then(Value::as_str))
        .collect();
    Some(format!("= {content}"))
}

fn command(step: u32, next: &Value, wake: &Notify) -> [Chunk; 2] {
    let (name, input) = match step {
        0 => ("spawn_agent", json!({"name":"alpha","task":"first"})),
        1 => ("progress_updates", json!({"interval_ms":5000})),
        2 => ("progress_updates", next.clone()),
        3 => {
            wake.notify_one();
            ("wait_agents", json!({"targets":["alpha"]}))
        }
        _ => return [Chunk::text_end(0, "lead 5"), Chunk::Finish(Finish::Stop)],
    };
    [
        Chunk::tool_call(0, format!("lead-{step}"), name, input),
        Chunk::Finish(Finish::ToolCalls),
    ]
}

async fn replay(row: Replacement) -> Test {
    let agent = Agent::builder("lead")
        .model("offline", "gpt-6-luna")
        .compaction(None)
        .build()?;
    let record = Arc::new(Mutex::new(Record::default()));
    let release = Arc::new(Notify::new());
    let wake = release.clone();
    let answers = record.clone();
    let index = AtomicU32::new(0);
    let lead = agent.session().model_provider("offline", move |request: ModelRequest| {
        let step = index.fetch_add(1, Ordering::SeqCst);
        if matches!(step, 2 | 3)
            && let Some(reply) = last_reply(&request)
        {
            answers.lock().unwrap_or_else(|e| e.into_inner()).replies.push(reply);
        }
        model_stream(command(step, &row.input, &wake))
    });
    let worker = agent.session().model_provider("offline", move |_: ModelRequest| {
        let gate = release.clone();
        stream::once(async move { gate.notified().await })
            .flat_map(|()| model_stream([Chunk::text_end(0, "alpha 1"), Chunk::Finish(Finish::Stop)]))
    });
    let events = record.clone();
    let options = TeamOptions {
        progress_updates: true,
        progressive_tool_disclosure: Some(false),
        ..Default::default()
    };
    let team = Team::builder(lead, worker)
        .options(options)
        .on_event(move |event| {
            if let AgentTeamEvent::Progress(progress) = event {
                events
                    .lock()
                    .map_err(|_| Error::host("events"))?
                    .notices
                    .push(json!([progress.phase, progress.reason]));
            }
            Ok(())
        })
        .open()?;
    let result = team.run("hi").await;
    team.close().await?;
    assert_eq!(result?.text, row.text);
    let captured = record.lock().map_err(|_| "progress")?;
    assert_eq!(captured.notices, row.progress);
    assert_eq!(captured.replies, row.seen);
    Ok(())
}

#[tokio::test]
async fn progress_replacement_stops_old_delivery_and_projects_the_interval() -> Test {
    let fixture = include_str!("team_progress_replacement.json");
    for row in serde_json::from_str::<Vec<Replacement>>(fixture)? {
        tokio::time::timeout(std::time::Duration::from_secs(5), replay(row)).await??;
    }
    Ok(())
}
