//! Wide admission limits must not allocate their nominal size or truncate on the packet boundary.
use ai_agent_sdk::{Agent, Chunk, Compaction, Finish, ModelRequest, model_stream};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

#[tokio::test]
async fn a_safe_integer_ceiling_preserves_the_request_and_the_checkpoint() -> Result<(), Box<dyn std::error::Error>> {
    let cases: Value = serde_json::from_str(include_str!("wide_options.json"))?;
    const LARGE: u64 = 9_007_199_254_740_991;
    let policy = Compaction {
        auto: false,
        max_input_tokens: Some(100_000),
        max_summary_input_chars: LARGE,
        max_tool_result_chars: LARGE,
        max_summary_request_chars: LARGE,
        compaction_retries: LARGE,
        max_overflow_retries: LARGE,
        max_summary_stream_events: LARGE,
        max_summary_request_bytes: LARGE,
        max_summary_response_bytes: LARGE,
        ..Default::default()
    };
    let text = "one two three four five six seven eight nine ten ".repeat(60);
    let calls = Arc::new(AtomicUsize::default());
    let count = calls.clone();
    let value = text.clone();
    let mut session = Agent::builder("a")
        .instructions("x")
        .model("p", "gpt-6-luna")
        .memory(false)
        .compaction(Some(policy))
        .build()?
        .session()
        .model_provider("p", move |_: ModelRequest| {
            let text = if count.fetch_add(1, Ordering::Relaxed) == 3 {
                "short summary"
            } else {
                &value
            };
            model_stream([
                Chunk::text_end(0, text),
                Chunk::usage(2, 3),
                Chunk::Finish(Finish::Stop),
            ])
        })
        .open()?;
    for _ in 0..3 {
        session.run(text.clone()).await?;
    }
    let summary = session.compact(Duration::from_secs(5)).await?.ok_or("missing result")?;
    let actual = json!([summary.summary, calls.load(Ordering::Relaxed)]);
    for name in ["tool", "input", "request", "retries"] {
        assert_eq!(cases.get(name), Some(&actual));
    }
    Ok(())
}

fn seed_response(request: &ModelRequest) -> &'static str {
    let found = request
        .messages
        .iter()
        .flat_map(|m| m.blocks())
        .any(|block| matches!(block,ai_agent_sdk::Content::Text(t) if t.contains("Fact from memory")));
    if found { "ok" } else { "absent" }
}

#[tokio::test]
async fn safe_memory_limits_and_seeds_are_independent_between_sessions() -> Result<(), Box<dyn std::error::Error>> {
    use ai_agent_sdk::{AgentMemoryConfig, AgentMemoryKind, AgentMemorySeed};
    const LARGE: u64 = 9_007_199_254_740_991;
    let cases: Value = serde_json::from_str(include_str!("wide_options.json"))?;
    let settings = AgentMemoryConfig {
        max_items: LARGE,
        max_item_chars: LARGE,
        max_injected_chars: LARGE,
        max_stored_chars: LARGE,
        seed: vec![AgentMemorySeed::new(AgentMemoryKind::Fact, "Fact from memory").id("letter")],
        ..Default::default()
    };
    settings.validate()?;
    let mut invalid = settings.clone();
    invalid.seed.extend(settings.seed.iter().cloned());
    assert!(invalid.validate().is_err());
    let agent = Agent::builder("a")
        .model("p", "gpt-6-luna")
        .instructions("x")
        .memory_config(settings)
        .build()?;
    let start = || {
        agent
            .session()
            .model_provider("p", |request: ModelRequest| {
                let value = seed_response(&request);
                model_stream([Chunk::text_end(0, value), Chunk::Finish(Finish::Stop)])
            })
            .open()
    };
    let mut first = start()?;
    let mut second = start()?;
    let memory = first.memory().ok_or("not enabled")?;
    assert!(memory.forget("letter")?);
    let (empty, seeded) = tokio::join!(first.run("ask"), second.run("ask"));
    assert_eq!(empty?.text, "absent");
    let text = seeded?.text;
    assert_eq!(Some(&json!([text, text == "ok"])), cases.get("memory"));
    Ok(())
}
