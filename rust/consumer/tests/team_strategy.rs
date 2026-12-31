//! Check the public delegation guidance, presets and nested team controls against 0.1.19.
use ai_agent_sdk::{
    Agent, Chunk, Finish, ModelRequest, Team, model_stream,
    team::{self, DelegationMode, Limits, TeamOptions, WorkerRole},
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn roles(items: Vec<WorkerRole>) -> Value {
    let mut values = Vec::new();
    for role in items {
        let mut item = json!({"name":role.name,"description":role.description,"whenToUse":role.when_to_use});
        if let Some(fields) = item.as_object_mut() {
            if let Some(description) = role.instructions {
                fields.insert("instructions".into(), json!(description));
            }
            if let Some(context) = role.context {
                fields.insert("context".into(), json!(context));
            }
            if let Some(tools) = role.tools {
                fields.insert("tools".into(), json!(tools));
            }
        }
        values.push(item);
    }
    json!(values)
}

async fn surface(depth: u32) -> Test<Value> {
    let log = Arc::new(Mutex::new(Vec::<String>::new()));
    let output = log.clone();
    let lead = Agent::builder("lead")
        .instructions("Lead.")
        .model("offline", "gpt-6-luna")
        .build()?;
    let worker = Agent::builder("worker")
        .instructions("Work.")
        .model("offline", "gpt-6-luna")
        .build()?;
    let session = lead.session().model_provider("offline", move |request: ModelRequest| {
        if let Ok(mut tools) = output.lock() {
            tools.extend(
                request
                    .tools
                    .iter()
                    .map(|tool| tool.name.as_str())
                    .filter(|name| matches!(*name, "spawn_agent" | "spawn_agents" | "close_agent" | "wait_agents"))
                    .map(str::to_owned),
            );
        }
        model_stream([Chunk::text_end(0, "done"), Chunk::Finish(Finish::Stop)])
    });
    let other = worker
        .session()
        .model_provider("offline", |_: ModelRequest| model_stream([Chunk::Finish(Finish::Stop)]));
    let team = Team::builder(session, other)
        .id("child")
        .limits(Limits {
            max_depth: Some(1),
            ..Default::default()
        })
        .options(TeamOptions {
            lead_description: Some("coordinator".into()),
            team_depth: Some(2),
            parent_team_id: Some("parent".into()),
            depth: Some(depth),
            allow_model_worker_cancellation: Some(false),
            auto_lead_coordination: Some(false),
            progressive_tool_disclosure: Some(false),
            ..Default::default()
        })
        .open()?;
    team.run("probe").await?;
    let view = team.snapshot().await?;
    team.close().await?;
    Ok(json!({"parent":view.parent_team_id,"depth":view.depth,"tools":*log.lock().map_err(|_|"log")?}))
}

#[tokio::test]
async fn delegation_presets_strategy_and_nested_surface_match_typescript() -> Test {
    let expected: Value = serde_json::from_str(include_str!("team_strategy.json"))?;
    let actual = json!({
        "defaultMs":team::DEFAULT_SPAWN_SETUP_TIMEOUT_MS,
        "roles":roles(team::managed_agent_role_presets(["inspect","search"])),
        "defaults":roles(team::managed_agent_role_presets(Vec::<String>::new())),
        "explicit":team::build_delegation_strategy(DelegationMode::Explicit),
        "proactive":team::build_delegation_strategy(Default::default()),
        "guidance":team::DELEGATION_STRATEGY, "runtime":team::MANAGED_DELEGATION_RUNTIME,
        "root":surface(0).await?,
        "child":surface(1).await?,
    });
    assert_eq!(actual, expected);
    Ok(())
}
