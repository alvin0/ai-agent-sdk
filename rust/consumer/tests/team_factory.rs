//! Heterogeneous workers use the same factories, lifecycle order and deadlines as managed delegation.
use ai_agent_sdk::{
    Agent, Cancel, Chunk, Content, Error, Finish, Hook, HookData, HookEvent, HookInput, HookOutput, ModelRequest,
    SessionBuilder, Team, model_stream,
    team::{Task, TeamOptions, TeamUsage, Worker, WorkerRequest},
    tool,
};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Log = Arc<Mutex<Vec<Value>>>;
fn push(log: &Log, value: Value) {
    if let Ok(mut calls) = log.lock() {
        calls.push(value)
    }
}
fn probe(name: &str, description: &str) -> Arc<dyn ai_agent_sdk::Tool> {
    Arc::new(tool(
        name.to_owned(),
        description.to_owned(),
        json!({"type":"object"}),
        |_: Value, _| async { Ok("ok") },
    ))
}
fn agent(name: &str) -> Result<Agent, Error> {
    Agent::builder(format!("member-{name}"))
        .instructions(format!("Private {name}"))
        .model("offline", "gpt-6-luna")
        .tool(tool(
            format!("own_{name}"),
            "probe",
            json!({"type":"object"}),
            |_: Value, _| async { Ok("ok") },
        ))
        .build()
}

fn lifecycle(input: &HookInput, mode: &str, record: &Log) -> Result<HookOutput, Error> {
    let id = &input.agent_id;
    let kind = &input.agent_type;
    let mut answer = HookOutput::default();
    match input.data() {
        HookData::SubagentStart { task } => {
            push(record, json!(["SubagentStart", id, kind, task, null, null]));
            if mode == "start-block" {
                answer = answer.block("do not delegate")
            }
        }
        HookData::SubagentStop {
            last_assistant_message,
            stop_hook_active,
        } => {
            push(
                record,
                json!(["SubagentStop", id, kind, null, last_assistant_message, stop_hook_active]),
            );
            if mode == "stop-block" && !*stop_hook_active {
                answer = answer.block("one more pass")
            }
        }
        _ => return Err(Error::host("wrong event")),
    }
    Ok(answer)
}

fn callbacks(mut session: SessionBuilder, mode: &'static str, log: Log) -> SessionBuilder {
    for event in [HookEvent::SubagentStart, HookEvent::SubagentStop] {
        let record = log.clone();
        session = session.lifecycle_hook(Hook::new(event), move |input| {
            std::future::ready(lifecycle(&input, mode, &record))
        });
    }
    session
}
async fn make(input: WorkerRequest, mode: &'static str, log: Log, calls: Log) -> Result<SessionBuilder, Error> {
    let name = input.name;
    push(
        &log,
        json!([
            "definition",
            name,
            input.task,
            input.context,
            input.specialty,
            input.role,
            input.writes,
            input.depends_on
        ]),
    );
    if mode == "definition" {
        return Err(Error::host("definition failed"));
    }
    if mode == "timeout" {
        return std::future::pending().await;
    }
    let count = AtomicUsize::new(0);
    let builder = agent(&name)?
        .session()
        .model_provider("offline", move |request: ModelRequest| {
            let system = request.system.clone();
            let private = format!("Private {name}");
            let tools = request
                .tools
                .iter()
                .map(|t| t.name.as_str())
                .filter(|s| matches!(*s, "scoped" | "base") || s.starts_with("own_"))
                .collect::<Vec<_>>();
            let messages = json!(request.messages).to_string();
            push(
                &calls,
                json!([
                    system.contains(private.as_str()).then_some(private),
                    tools,
                    messages.contains("one more pass")
                ]),
            );
            let text = match (name.as_str(), count.fetch_add(1, Ordering::SeqCst)) {
                ("alpha", 0) => "checked",
                ("alpha", _) => "revised",
                _ => "done",
            };
            futures_util::stream::iter(if mode == "failure" {
                vec![Err(Error::model("BROKEN", "declined"))]
            } else {
                vec![Ok(Chunk::text_end(0, text)), Ok(Chunk::Finish(Finish::Stop))]
            })
        });
    Ok(callbacks(builder, mode, log))
}
fn open(mode: &'static str, log: &Log, calls: Log) -> Test<Team> {
    let lead = Agent::builder("lead").model("offline", "gpt-6-luna").build()?;
    let session = lead.session().model_provider("offline", |_: ModelRequest| {
        model_stream([Chunk::text_end(0, "unused"), Chunk::Finish(Finish::Stop)])
    });
    factories(session, mode, log, calls)
}

fn factories(session: SessionBuilder, mode: &'static str, log: &Log, calls: Log) -> Test<Team> {
    let definitions = log.clone();
    let sessions = log.clone();
    Ok(Team::from_lead(session)
        .id("project")
        .lead_conversation_id("lead-chat")
        .options(TeamOptions {
            progressive_tool_disclosure: Some(false),
            spawn_timeout_ms: Some(if mode == "timeout" { 30 } else { 1000 }),
            ..Default::default()
        })
        .worker_factory(move |input| make(input, mode, definitions.clone(), calls.clone()))
        .worker_session_tools([probe("base", "default")])
        .worker_session_options_factory(move |input, builder| {
            push(&sessions, json!(["session", input.name]));
            std::future::ready(if mode == "session" {
                Err(Error::host("options failed"))
            } else {
                let session = builder.conversation_id(format!("chat-{}", input.name));
                if input.name == "alpha" {
                    Ok(session.tools([probe("scoped", "first"), probe("scoped", "last")]))
                } else {
                    Ok(session)
                }
            })
        })
        .open()?)
}

fn task() -> Task {
    Task {
        name: "alpha".into(),
        task: "check".into(),
        specialty: Some("audit".into()),
        writes: vec!["one".into()],
        ..Default::default()
    }
}

async fn refused(team: &Team, before: TeamUsage, error: Error, row: &Value) -> Test {
    let message = row
        .pointer("/spawn/1")
        .and_then(Value::as_str)
        .ok_or("missing failure")?;
    assert_eq!(error.to_string(), message);
    assert!(team.workers().await.is_empty());
    let after = team.total_usage().await;
    assert_eq!(before.usage, after.usage);
    assert_eq!(before.authoritative, after.authoritative);
    assert!(
        team.usage()
            .await
            .iter()
            .all(|row| row.model_calls == 0 && row.runs == 0)
    );
    Ok(())
}

async fn publish_beta(team: &Team) -> Test {
    let beta = team
        .spawn(Task {
            name: "beta".into(),
            task: "publish".into(),
            depends_on: vec!["alpha".into()],
            ..Default::default()
        })
        .await?;
    assert_eq!(beta.conversation_id(), Some("chat-beta"));
    assert_eq!(beta.result().await?.text, "done");
    Ok(())
}

async fn settled(team: &Team, worker: Worker, mode: &str, row: &Value) -> Test {
    assert_eq!(row.get("spawn"), Some(&json!("ok")));
    assert_eq!(worker.conversation_id(), Some("chat-alpha"));
    if matches!(mode, "failure" | "start-block") {
        let error = worker.result().await.err().ok_or("expected refusal")?;
        let expected = row
            .pointer("/workers/0/2")
            .and_then(Value::as_str)
            .ok_or("worker error")?;
        assert!(error.to_string().ends_with(expected), "{error}");
    } else {
        let answer = worker.result().await?;
        assert_eq!(row.pointer("/result/value/text"), Some(&json!(answer.text)));
    }
    if mode == "ok" {
        publish_beta(team).await?;
    }
    Ok(())
}

async fn replay(mode: &'static str, row: &Value) -> Test {
    let log = Log::default();
    let calls = Log::default();
    let team = open(mode, &log, calls.clone())?;
    let cancel = Cancel::new();
    if mode == "cancel" {
        cancel.cancel("cancelled by caller")
    }
    let before = team.total_usage().await;
    match team.spawn_with_cancel(task(), cancel).await {
        Err(error) => refused(&team, before, error, row).await?,
        Ok(worker) => settled(&team, worker, mode, row).await?,
    }
    assert_eq!(row.get("members"), Some(&roster(&team).await?), "{mode}");
    team.close().await?;
    assert_eq!(row.get("log"), Some(&json!(*log.lock().map_err(|_| "log")?)), "{mode}");
    assert_eq!(
        row.get("calls"),
        Some(&json!(*calls.lock().map_err(|_| "calls")?)),
        "{mode}"
    );
    Ok(())
}
#[tokio::test]
async fn factories_receive_resolved_requests_and_hooks_control_the_worker() -> Test {
    let examples: Vec<Value> = serde_json::from_str(include_str!("team_wiring.json"))?;
    for mode in [
        "ok",
        "definition",
        "session",
        "failure",
        "start-block",
        "stop-block",
        "cancel",
        "timeout",
    ] {
        let row = examples
            .iter()
            .find(|r| r.get("mode") == Some(&json!(mode)))
            .ok_or("missing reference")?;
        replay(mode, row).await?;
    }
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

async fn roster(team: &Team) -> Test<Value> {
    let snapshot = team.snapshot().await?;
    Ok(json!(
        snapshot
            .members
            .iter()
            .filter(|worker| worker.attached)
            .map(|worker| { json!([worker.name, worker.agent_id, worker.conversation_id]) })
            .collect::<Vec<_>>()
    ))
}

#[tokio::test]
async fn delegated_spawns_resume_only_after_the_real_session_joins() -> Test {
    let rows: Vec<Value> = serde_json::from_str(include_str!("team_wiring.json"))?;
    let row = rows
        .iter()
        .find(|r| r.get("held") == Some(&Value::Bool(false)))
        .ok_or("missing immediate delegation")?;
    let log = Log::default();
    let turns = Log::default();
    let output = turns.clone();
    let session = Agent::builder("lead")
        .model("offline", "gpt-6-luna")
        .build()?
        .session()
        .model_provider("offline", move |request: ModelRequest| {
            let results = replies(&request);
            let (name, args) = match results.len() {
                0 => (
                    "spawn_agent",
                    json!({"name":"alpha","task":"check","specialty":"audit","writes":["one"]}),
                ),
                1 => ("wait_agents", json!({"targets":["alpha"]})),
                _ => {
                    push(&output, json!(results));
                    return model_stream([Chunk::text_end(0, "lead answer"), Chunk::Finish(Finish::Stop)]);
                }
            };
            model_stream([Chunk::tool_call(0, name, name, args), Chunk::Finish(Finish::ToolCalls)])
        });
    let team = factories(session, "ok", &log, Log::default())?;
    let reply = tokio::time::timeout(std::time::Duration::from_secs(3), team.run("send")).await??;
    assert_eq!(row.get("text"), Some(&json!(reply.text)));
    assert_eq!(row.get("members"), Some(&roster(&team).await?));
    assert_eq!(row.get("results"), turns.lock().map_err(|_| "turns")?.first());
    assert_eq!(row.get("log"), Some(&json!(*log.lock().map_err(|_| "log")?)));
    team.close().await?;
    Ok(())
}

#[test]
fn worker_overlay_preserves_sources_only_for_the_same_tool_and_uses_the_last_schema() {
    let original = probe("read", "existing");
    let retained = probe("keep", "same");
    let tools = std::collections::HashMap::from([
        ("read".to_owned(), original.clone()),
        ("keep".to_owned(), retained.clone()),
    ]);
    let next = tool("read", "replacement", json!({"type":"object"}), |_: Value, _| async {
        Ok(2)
    })
    .output_schema(json!({"type":"number"}));
    let mut definition = ai_agent_sdk::AgentDefinition::new("worker".to_owned());
    definition.tool_sources.insert("read".to_owned(), "secret".to_owned());
    definition.tool_sources.insert("keep".to_owned(), "public".to_owned());
    definition
        .tool_outputs
        .insert("keep".to_owned(), Arc::new(json!({"type":"string"})));
    let bound = definition.worker_tools(vec![original, retained, Arc::new(next)], &tools);
    assert_eq!(bound.len(), 2);
    assert_eq!(
        definition.tools.first().map(|s| s.description.as_str()),
        Some("replacement")
    );
    assert!(!definition.tool_sources.contains_key("read"));
    assert_eq!(definition.tool_sources.get("keep").map(String::as_str), Some("public"));
    assert_eq!(
        definition.tool_outputs.get("read").map(Arc::as_ref),
        Some(&json!({"type":"number"}))
    );
    assert!(!definition.tool_outputs.contains_key("keep"));
}

#[path = "team_factory/settlement.rs"]
mod settlement;
