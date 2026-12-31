//! The lead sees the worker call and its batch under the same identity as 0.1.19.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, Hook, HookData, HookEvent, HookInput, ModelRequest, Team, team::Task, tool,
};
use futures_util::stream;
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

type Test = Result<(), Box<dyn std::error::Error>>;

fn respond(which: usize) -> impl futures_util::Stream<Item = Result<Chunk, Error>> {
    let chunks = if which < 2 {
        let name = if which == 0 { "t" } else { "unknown" };
        vec![
            Chunk::tool_call(0, name, name, json!({})),
            Chunk::Finish(Finish::ToolCalls),
        ]
    } else {
        vec![Chunk::text_end(0, "seen"), Chunk::Finish(Finish::Stop)]
    };
    stream::iter(chunks.into_iter().map(Ok))
}

fn record(output: &Mutex<Vec<Value>>, event: HookEvent, input: HookInput) {
    let (name, args) = match input.data() {
        HookData::PreToolUse { tool, .. } | HookData::PostToolUse { tool, .. } => {
            (json!(tool.tool_name), tool.args.clone())
        }
        HookData::PostToolBatch { calls } => (
            json!(calls.iter().map(|call| &call.tool_name).collect::<Vec<_>>()),
            Value::Null,
        ),
        _ => (Value::Null, Value::Null),
    };
    if let Ok(mut rows) = output.lock() {
        rows.push(json!([
            format!("{event:?}"),
            name,
            input.agent_id,
            input.agent_type,
            args,
            "-"
        ]));
    }
}

#[tokio::test]
async fn worker_and_batch_expose_the_same_identity_even_after_unknown_tools() -> Test {
    let expected: Value = serde_json::from_str(include_str!("team_hook_input.json"))?;
    let log = Arc::new(Mutex::new(Vec::new()));
    let agent = Agent::builder("worker")
        .model("p", "gpt-6-luna")
        .instructions("Work.")
        .tool(tool("t", "t", json!({"type":"object"}), |_: Value, _| async { Ok(1) }))
        .build()?;
    let calls = AtomicUsize::new(0);
    let mut worker = agent.session().model_provider("p", move |_: ModelRequest| {
        respond(calls.fetch_add(1, Ordering::SeqCst))
    });
    for event in [HookEvent::PreToolUse, HookEvent::PostToolUse, HookEvent::PostToolBatch] {
        let output = log.clone();
        worker = worker.lifecycle_hook(Hook::new(event), move |input| {
            record(&output, event, input);
            std::future::ready(Ok(Default::default()))
        });
    }
    let lead = Agent::builder("lead")
        .model("p", "gpt-6-luna")
        .instructions("Lead.")
        .build()?;
    let session = lead.session().model_provider("p", |_: ModelRequest| respond(2));
    let team = Team::builder(session, worker).open()?;
    let handle = team
        .spawn(Task {
            name: "ann".into(),
            task: "look".into(),
            ..Default::default()
        })
        .await?;
    handle.result().await?;
    team.close().await?;
    let actual = log.lock().map_err(|_| "events")?;
    assert_eq!(Some(&json!(*actual)), expected.get("worker"));
    Ok(())
}
