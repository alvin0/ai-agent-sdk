//! A worker template may override its tools independently of a definition factory.
use ai_agent_sdk::{
    Agent, Cancel, Chunk, Error, Finish, ModelRequest, SessionBuilder, Team, Tool, model_stream,
    team::{Task, TeamOptions},
    tool,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Log = Arc<Mutex<Vec<Vec<String>>>>;

fn session(name: &str, calls: Log) -> Test<SessionBuilder> {
    let agent = Agent::builder(name)
        .model("offline", "gpt-6-luna")
        .instructions("Work.")
        .build()?;
    Ok(agent.session().model_provider("offline", move |request: ModelRequest| {
        let tools: Vec<_> = request
            .tools
            .iter()
            .map(|t| t.name.clone())
            .filter(|name| matches!(name.as_str(), "base" | "extra"))
            .collect();
        if let Ok(mut rows) = calls.lock() {
            let start = rows.len() % 2 == 0;
            let selected = tools.first().cloned();
            rows.push(tools);
            if start && let Some(name) = selected {
                return model_stream([
                    Chunk::tool_call(0, name.clone(), name, json!({})),
                    Chunk::Finish(Finish::ToolCalls),
                ]);
            }
        }
        model_stream([Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)])
    }))
}

fn task(name: &str) -> Task {
    Task {
        name: name.into(),
        task: "work".into(),
        ..Default::default()
    }
}

fn probe(name: &'static str, calls: Arc<Mutex<Vec<String>>>) -> Arc<dyn Tool> {
    Arc::new(tool(name, name, json!({"type":"object"}), move |_: Value, _| {
        if let Ok(mut rows) = calls.lock() {
            rows.push(name.into());
        }
        async { Ok("ok") }
    }))
}

fn fixture() -> Test<Value> {
    Ok(serde_json::from_str(include_str!("team_template.json"))?)
}

#[tokio::test]
async fn session_overrides_apply_to_templates_without_a_definition_factory() -> Test {
    let calls = Log::default();
    let names = Arc::new(Mutex::new(Vec::new()));
    let log = names.clone();
    let team = Team::builder(session("lead", calls.clone())?, session("worker", calls.clone())?)
        .options(TeamOptions {
            progressive_tool_disclosure: Some(false),
            ..Default::default()
        })
        .worker_session_tools([probe("base", names.clone())])
        .worker_session_options_factory(move |input, options| {
            if let Ok(mut rows) = log.lock() {
                rows.push(input.name.clone());
            }
            let options = options.conversation_id(format!("id-{}", input.name));
            std::future::ready(Ok(if input.name == "one" {
                options.tools([probe("extra", log.clone())])
            } else {
                options
            }))
        })
        .open()?;
    let mut members = Vec::new();
    for name in ["one", "two"] {
        let worker = team.spawn(task(name)).await?;
        worker.result().await?;
        members.push(json!([worker.name(), worker.conversation_id()]));
    }
    let actual = json!({
        "log":*names.lock().map_err(|_|"log")?,
        "calls":*calls.lock().map_err(|_|"calls")?,
        "members":members
    });
    assert_eq!(fixture()?.get("template"), Some(&actual));
    team.close().await?;
    Ok(())
}

#[tokio::test]
async fn abort_in_the_session_callback_rolls_back_without_starting_a_model() -> Test {
    let calls = Log::default();
    let entered = Arc::new(Notify::new());
    let start = entered.clone();
    let team = Team::builder(session("lead", calls.clone())?, session("worker", calls.clone())?)
        .worker_session_options_factory(move |_, _| {
            start.notify_one();
            std::future::pending()
        })
        .open()?;
    let cancel = Cancel::new();
    let before = team.total_usage().await;
    let spawn = team.spawn_with_cancel(task("pending"), cancel.clone());
    let (outcome, ()) = tokio::join!(spawn, async {
        entered.notified().await;
        cancel.cancel("change of plan");
    });
    let Err(Error::Cancelled { reason }) = outcome else {
        return Err("setup did not propagate cancellation".into());
    };
    let after = team.total_usage().await;
    assert_eq!(before.usage, after.usage);
    assert_eq!(before.authoritative, after.authoritative);
    assert!(
        team.usage()
            .await
            .iter()
            .all(|row| row.model_calls == 0 && row.runs == 0)
    );
    let workers = team.workers().await;
    let actual = json!({
        "error":reason,
        "workers":workers.iter().map(ai_agent_sdk::team::Worker::name).collect::<Vec<_>>(),
        "calls":calls.lock().map_err(|_|"calls")?.len()
    });
    assert_eq!(fixture()?.get("aborted"), Some(&actual));
    team.close().await?;
    Ok(())
}
