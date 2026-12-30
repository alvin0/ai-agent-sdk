//! Direct invocations use an existing journal without inserting a new prompt.
use ai_agent_sdk::{
    Agent, Chunk, Finish, History, HistoryWrite, Limits, ModelRequest, Role, run_agent, run_turn, tool,
};
use futures_util::stream;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn reply(kind: &str, first: bool) -> Vec<Chunk> {
    if kind == "tool" && first {
        return vec![
            Chunk::tool_call(0, "a", "t", json!({})),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::ToolCalls),
        ];
    }
    let text = match kind {
        "marker" => "<<deep-mode:answer-unchanged>>",
        "tool" => "done",
        _ => "ok",
    };
    let mut updates = vec![Chunk::text_start(0), Chunk::delta(0, text), Chunk::text_end(0, text)];
    if kind != "missing" {
        updates.push(Chunk::usage(5, 2));
    }
    updates.push(Chunk::Finish(Finish::Stop));
    updates
}

async fn run(entry: &str, kind: &'static str) -> Test<Value> {
    let mut history = History::new(Default::default())?;
    history.append(HistoryWrite::user("q", "hi"))?;
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = requests.clone();
    let builder = Agent::builder("a")
        .model("p", "test")
        .tool(tool("t", "t", json!({"type":"object"}), |_: Value, _| async { Ok(1) }))
        .build()?
        .session()
        .limits(Limits {
            total_tokens: (kind == "missing").then_some(50),
            ..Default::default()
        })
        .model_provider("p", move |request: ModelRequest| {
            let first = !request.messages.iter().any(|message| message.role() == Role::Assistant);
            if let Ok(mut log) = seen.lock() {
                log.push(request.messages.iter().map(|m| m.role.clone()).collect::<Vec<_>>());
            }
            stream::iter(reply(kind, first).into_iter().map(Ok))
        });
    let mut direct = match entry {
        "runTurn" => run_turn(builder, history)?,
        _ => run_agent(builder, history)?,
    };
    let mut stream = direct.stream();
    let mut events = Vec::new();
    while let Some(event) = stream.next().await {
        events.push(event?.kind());
    }
    let reply = stream.finish().await?;
    let history = direct.into_history();
    let journal: Vec<_> = history.surface().map(|node| node.message.role.clone()).collect();
    let rows = requests.lock().map_err(|_| "requests")?;
    Ok(json!({
        "entry": entry, "kind": kind, "events": events, "requests": *rows,"journal": journal,
        "result": {"text":reply.text,"reason":{"kind":reply.reason.kind()},"steps":reply.steps,
            "toolCalls":reply.tool_calls,"usage":reply.usage}
    }))
}

#[tokio::test]
async fn direct_entry_points_preserve_the_supplied_journal_and_event_order() -> Test {
    let rows: Vec<Value> = serde_json::from_str(include_str!("direct.json"))?;
    for entry in ["runTurn", "runAgent"] {
        for kind in ["simple", "marker", "tool", "missing"] {
            let expected = rows
                .iter()
                .find(|row| row.get("kind") == Some(&json!(kind)) && row.get("entry") == Some(&json!(entry)));
            assert_eq!(Some(&run(entry, kind).await?), expected, "{entry} {kind}");
        }
    }
    Ok(())
}
