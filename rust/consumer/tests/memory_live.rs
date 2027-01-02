//! Independent task memory, snapshots, and the extent of a shared session handle.
use ai_agent_sdk::{
    Agent, AgentMemory, AgentMemoryConfig, AgentMemoryKind, AgentMemorySeed, Chunk, Error, Finish, MemoryErrorCode,
    Message, ModelRequest, Session, model_stream, resolve_memory_config, system_clock,
};
use serde_json::{Value, json};

type Test = Result<(), Box<dyn std::error::Error>>;

fn view(memory: &AgentMemory) -> Result<Value, Error> {
    let snapshot = memory.snapshot()?;
    let items: Vec<_> = memory
        .items()?
        .iter()
        .map(|row| json!([row.id, row.kind, row.content]))
        .collect();
    assert_eq!(items.len(), snapshot.items().len());
    Ok(json!({"version":snapshot.version(), "explicit":snapshot.explicit_original_objective(), "items":items}))
}

fn live(session: &Session) -> Result<AgentMemory, &'static str> {
    session.memory().ok_or("memory disabled")
}

#[tokio::test]
async fn attached_notes_survive_reset_and_restoration_preserves_the_explicit_marker() -> Test {
    let config = AgentMemoryConfig {
        seed: vec![
            AgentMemorySeed::new(AgentMemoryKind::Constraint, "before").id("memory-7"),
            AgentMemorySeed::new(AgentMemoryKind::Constraint, "  keep dates  ").id("memory-7"),
        ],
        ..Default::default()
    };
    assert!(resolve_memory_config(Some(config.clone())).is_err());
    let memory = AgentMemory::new(config, system_clock())?;
    let agent = Agent::builder("notes")
        .model("p", "test")
        .instructions("Focus.")
        .build()?;
    let builder = || {
        agent
            .session()
            .model_provider("p", |_: ModelRequest| model_stream([Chunk::Finish(Finish::Stop)]))
    };
    let mut first = builder().shared_memory(memory.clone()).open()?;
    let second = builder().shared_memory(memory.clone()).open()?;
    let old = Message::user_text("old", "draft");
    live(&first)?.capture_original_objective(&old)?;
    live(&second)?.rewrite_captured_objective([&old], &Message::user_text("new", "edited"))?;
    let edit = view(&memory)?;
    let saved = live(&first)?.snapshot()?;
    let copy = AgentMemory::from_snapshot(saved.clone(), Default::default(), system_clock())?;
    let third = builder().memory_snapshot(saved).open()?;
    copy.remember(AgentMemorySeed::new(AgentMemoryKind::Decision, "archive"))?;
    live(&second)?.remember(AgentMemorySeed::new(AgentMemoryKind::Objective, "explicit").id("original-objective"))?;
    let kept = AgentMemory::from_snapshot(memory.snapshot()?, Default::default(), system_clock())?;
    kept.rewrite_captured_objective(
        [&Message::user_text("old", "explicit")],
        &Message::user_text("new", "ignored"),
    )?;
    first.reset().await?;
    live(&second)?.forget("memory-7")?;
    let codes = json!({
        "BINDING_REQUIRED":MemoryErrorCode::BindingRequired.code(),
        "BINDING_MISMATCH":MemoryErrorCode::BindingMismatch.code(),
        "INVALID_SCOPE":MemoryErrorCode::InvalidScope.code(),
    });
    let expected: Value = serde_json::from_str(include_str!("memory_live.json"))?;
    assert_eq!(
        json!({"edit":edit,"copy":view(&copy)?,"kept":view(&kept)?,"reset":view(&live(&first)?)?,
        "live":view(&memory)?,"restored":view(&live(&third)?)?,"codes":codes}),
        expected
    );
    Ok(())
}
