//! Replay the collaboration API calls from a managed lead using only the public SDK.
#[path = "team_board/deadlines.rs"]
mod deadlines;
#[path = "team_board/observed.rs"]
mod observed;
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

type BatchTest<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn batch_input(index: usize) -> Value {
    use serde_json::json;
    if index >= 6 {
        let task = json!({"name":"w","task":"read","item_id":"same"});
        return match index {
            6 => json!({"tasks":[{"name":"w","task":"read","item_ids":["unused"]}]}),
            7 => json!({"tasks":[]}),
            8 => json!({"tasks":[task,{"name":"other","task":"read","item_id":"same"}]}),
            _ => json!({"tasks":[task,{"name":"w","task":"read","item_id":"other"}]}),
        };
    }
    if index >= 4 {
        let tasks = ["a", "b", "c"]
            .map(|name| json!({"name": name, "task":format!("TASK-{name} do"), "item_id":format!("piece-{name}")}));
        if index == 5 {
            return json!({"tasks":tasks,"join":true});
        }
        return json!({"tasks":tasks});
    }
    if index < 2 {
        let tasks = ["a", "b", "c"].map(|name| json!({"name": name, "task":format!("TASK-{name} do")}));
        return json!({ "tasks": tasks });
    }
    let tasks: Vec<_> = (0..100)
        .map(|i| json!({"name":format!("n{i:x>59}"),"task":"t","item_id":format!("i{i:y>127}")}))
        .collect();
    if index == 3 {
        json!({"tasks":tasks,"join":true})
    } else {
        json!({"tasks":tasks})
    }
}

fn batch_lead(name: String, args: Value, log: Arc<Mutex<Value>>) -> impl ai_agent_sdk::Model {
    move |request: ModelRequest| {
        let values = commands(&request);
        let chunks = if let Some(reply) = values.first() {
            let notices: Vec<_> = request
                .messages
                .iter()
                .flat_map(|message| message.blocks())
                .filter_map(|block| match block {
                    Content::Text(text) if text.starts_with("Managed batch settlement") => Some(text.to_owned()),
                    _ => None,
                })
                .collect();
            if let Ok(mut log) = log.lock() {
                *log = serde_json::json!({"reply":reply, "notices":notices});
            }
            [Chunk::text_end(0, "lead 2"), Chunk::Finish(Finish::Stop)]
        } else {
            [
                Chunk::tool_call(0, "lead-1", name.clone(), args.clone()),
                Chunk::Finish(Finish::ToolCalls),
            ]
        };
        stream::iter(chunks.map(Ok))
    }
}

fn batch_options(index: usize) -> TeamOptions {
    let mut options = TeamOptions {
        progressive_tool_disclosure: Some(index < 2 || (4..6).contains(&index)),
        ..Default::default()
    };
    options.mailbox.max_message_bytes = (index == 0 || (4..6).contains(&index)).then_some(12);
    options.mailbox.max_mailbox_bytes = (index == 1).then_some(30);
    options
}

async fn replay_command(name: String, args: Value, options: TeamOptions) -> BatchTest<Value> {
    use ai_agent_sdk::team::Limits;
    let lead = Agent::builder("lead")
        .model("offline", "gpt-6-luna")
        .instructions("Lead.")
        .compaction(None)
        .build()?;
    let template = Agent::builder("worker")
        .model("offline", "gpt-6-luna")
        .instructions("Work.")
        .compaction(None)
        .build()?;
    let log = Arc::new(Mutex::new(Value::Null));
    let session = lead
        .session()
        .model_provider("offline", batch_lead(name, args, log.clone()));
    let worker = template.session().model_provider("offline", |_: ModelRequest| {
        ai_agent_sdk::model_stream([Chunk::Finish(Finish::Stop)])
    });
    let limits = Limits {
        workers: Some(100),
        queued: Some(100),
        ..Default::default()
    };
    let team = Team::builder(session, worker).limits(limits).options(options).open()?;
    let answer = team.run("hi").await;
    let workers = team.workers().await;
    team.close().await?;
    assert!(workers.is_empty());
    let answer = answer?;
    let mut observed = log.lock().map_err(|_| "reply")?.clone();
    let fields = observed.as_object_mut().ok_or("missing reply")?;
    fields.insert("text".into(), Value::String(answer.text));
    fields.insert("workers".into(), serde_json::json!([]));
    Ok(observed)
}

#[tokio::test]
async fn refused_mail_and_excessive_item_ids_do_not_start_workers() -> BatchTest {
    let rows: Vec<Value> = serde_json::from_str(include_str!("team_batch_admission.json"))?;
    assert_eq!(rows.len(), 10);
    for (index, row) in rows.into_iter().enumerate() {
        let observed = replay_command("spawn_agents".into(), batch_input(index), batch_options(index)).await?;
        assert_eq!(observed, row);
    }
    Ok(())
}

#[derive(Deserialize)]
struct ControlArguments {
    call: (String, Value),
    replies: Vec<String>,
    text: String,
}

#[tokio::test]
async fn invalid_targets_return_model_visible_tool_results() -> BatchTest {
    let fixture = include_str!("team_control_arguments.json");
    for row in serde_json::from_str::<Vec<ControlArguments>>(fixture)? {
        let options = TeamOptions {
            progressive_tool_disclosure: Some(false),
            ..Default::default()
        };
        let observed = replay_command(row.call.0, row.call.1, options).await?;
        assert_eq!(observed.get("text"), Some(&Value::String(row.text)));
        let reply = observed.get("reply").and_then(Value::as_str).ok_or("reply")?;
        assert_eq!(row.replies, vec![format!("= {reply}")]);
    }
    Ok(())
}

fn queued_team(entered: Arc<tokio::sync::Notify>, release: Arc<tokio::sync::Notify>) -> BatchTest<Team> {
    use ai_agent_sdk::team::Limits;
    let agent = |name| {
        Agent::builder(name)
            .model("offline", "gpt-6-luna")
            .instructions("Work.")
            .build()
    };
    let rows = ["alpha", "beta"].map(|name| serde_json::json!({"name":name, "task":format!("do {name}")}));
    let script = batch_lead(
        "spawn_agents".into(),
        serde_json::json!({"tasks":rows}),
        Arc::new(Mutex::new(Value::Null)),
    );
    let lead = agent("lead")?.session().model_provider("offline", script);
    let worker = agent("worker")?
        .session()
        .model_provider("offline", move |_: ModelRequest| {
            let started = Arc::clone(&entered);
            let permission = Arc::clone(&release);
            stream::once(async move {
                started.notify_one();
                permission.notified().await;
                Ok(Chunk::Finish(Finish::Stop))
            })
        });
    let limits = Limits {
        workers: Some(1),
        queued: Some(2),
        ..Default::default()
    };
    Ok(Team::builder(lead, worker).limits(limits).open()?)
}

async fn names(team: &Team) -> BatchTest<Value> {
    let rows = team.snapshot().await?.members;
    Ok(serde_json::json!(
        rows.into_iter().map(|row| row.name).collect::<Vec<_>>()
    ))
}

#[tokio::test]
async fn a_queued_batch_member_is_absent_until_its_own_start() -> BatchTest {
    use tokio::{
        sync::Notify,
        time::{Duration, timeout},
    };
    let fixture: Value = serde_json::from_str(include_str!("managed_admission_state.json"))?;
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let team = Arc::new(queued_team(entered.clone(), release.clone())?);
    let lead = team.clone();
    let running = tokio::spawn(async move { lead.run("hi").await });
    let wait = Duration::from_secs(5);
    timeout(wait, entered.notified()).await?;
    let snapshot = names(&team).await?;
    let workers = team
        .workers()
        .await
        .into_iter()
        .map(|w| w.name().to_owned())
        .collect::<Vec<_>>();
    release.notify_one();
    timeout(wait, entered.notified()).await?;
    release.notify_one();
    timeout(wait, running).await???;
    timeout(wait, team.when_quiet()).await??;
    let after = names(&team).await?;
    team.close().await?;
    let view = serde_json::json!({"snapshot":snapshot,"workers":workers,"after":after});
    assert_eq!(Some(&view), fixture.get("queued"));
    Ok(())
}

#[tokio::test]
async fn task_filters_require_a_known_status_when_present() -> BatchTest {
    replay(serde_json::from_str(include_str!("team_board_errors.json"))?).await
}
