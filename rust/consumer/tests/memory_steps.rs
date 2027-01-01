//! Live access to pinned memory between model requests and across tools.
use ai_agent_sdk::{
    Agent, AgentMemory, AgentMemoryKind, AgentMemorySeed, Chunk, Content, Error, Finish, ModelRequest, model_stream,
    tool,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex, OnceLock};

type Test = Result<(), Box<dyn std::error::Error>>;

fn note(id: &str, text: &str) -> AgentMemorySeed {
    AgentMemorySeed::new(AgentMemoryKind::Constraint, text).id(id)
}

fn reply(request: ModelRequest, seen: &Mutex<Vec<Value>>) -> [Chunk; 2] {
    let text = request
        .messages
        .iter()
        .flat_map(|m| m.blocks())
        .filter_map(|b| match b {
            Content::Text(t) => Some(t),
            _ => None,
        })
        .collect::<String>();
    let mut rows = seen.lock().unwrap_or_else(|e| e.into_inner());
    rows.push(json!([text.contains("Always use"), text.contains("Never reset")]));
    let id = match rows.len() {
        1 => "add",
        2 => "remove",
        _ => return [Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)],
    };
    [
        Chunk::tool_call(0, id, "t", json!({})),
        Chunk::Finish(Finish::ToolCalls),
    ]
}

fn change(memory: &AgentMemory, add: bool) -> Result<(), Error> {
    if add {
        memory.remember(note("next", "Never reset the test inbox"))?;
    } else {
        assert!(memory.forget("next")?);
    }
    Ok(())
}

#[tokio::test]
async fn each_request_sees_the_constraints_left_by_the_previous_tool() -> Test {
    let log = Arc::new(Mutex::new(Vec::new()));
    let calls = log.clone();
    let shared = Arc::new(OnceLock::<AgentMemory>::new());
    let tools = shared.clone();
    let write = tool("t", "t", json!({"type":"object"}), move |_: Value, ctx| {
        let tools = tools.clone();
        async move {
            let memory = tools.get().ok_or_else(|| Error::tool("missing memory"))?;
            change(memory, ctx.call_id == "add")?;
            Ok(1)
        }
    });
    let mut session = Agent::builder("a")
        .model("p", "gpt-6-luna")
        .instructions("x")
        .memory_config(ai_agent_sdk::AgentMemoryConfig {
            auto_capture_objective: false,
            ..Default::default()
        })
        .tool(write)
        .build()?
        .session()
        .model_provider("p", move |request| model_stream(reply(request, &calls)))
        .open()?;
    let memory = session.memory().ok_or("disabled")?;
    let kept = memory.remember(note("kept", "Always use the test inbox"))?;
    shared.set(memory.clone()).map_err(|_| "already initialized")?;
    assert_eq!(session.run("hi").await?.text, "ok");
    let expected: Value = serde_json::from_str(include_str!("memory_steps.json"))?;
    assert_eq!(
        Some(&json!(*log.lock().map_err(|_| "poisoned")?)),
        expected.get("steps")
    );
    assert_eq!(memory.remember(&kept)?.created_at, kept.created_at);
    assert!(memory.render(256)?.contains("Always use"));
    assert_eq!(Some(&json!(memory.render(256)?)), expected.get("rendered"));
    assert_eq!(Some(&json!(memory.render(None)?)), expected.get("defaultRender"));
    assert_eq!(memory.render(None)?, memory.render(12_000)?);
    assert!(memory.render(100).is_err());
    assert!(memory.remember(note("a b", "no")).is_err());
    assert!(memory.remember(note("other", "    ")).is_err());
    Ok(())
}

#[tokio::test]
async fn cloned_handles_compete_for_the_same_last_slot() -> Test {
    let agent = Agent::builder("a")
        .instructions("x")
        .model("p", "gpt-6-luna")
        .memory_config(ai_agent_sdk::AgentMemoryConfig {
            max_items: 1,
            ..Default::default()
        })
        .build()?;
    let session = agent
        .session()
        .model_provider("p", |_: ModelRequest| model_stream([Chunk::Finish(Finish::Stop)]))
        .open()?;
    let memory = session.memory().ok_or("disabled")?;
    let another = memory.clone();
    let start = std::sync::Barrier::new(2);
    let (left, right) = std::thread::scope(|scope| {
        let worker = scope.spawn(|| {
            start.wait();
            another.remember(note("left", "left")).is_ok()
        });
        start.wait();
        let right = memory.remember(note("right", "right")).is_ok();
        (worker.join(), right)
    });
    let left = left.map_err(|_| "concurrent writer failed")?;
    assert_ne!(left, right);
    drop(session);
    let items = another.items()?;
    let [saved] = items.as_slice() else {
        return Err("expected exactly one winner".into());
    };
    assert_eq!(saved.content, if left { "left" } else { "right" });
    assert!(memory.forget(&saved.id)?);
    assert!(another.items()?.is_empty());
    Ok(())
}
