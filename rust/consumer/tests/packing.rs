//! Count only observations that reach a model checkpoint. Leave evicted and retrieval data alone.
use ai_agent_sdk::{
    Cancel, ContextOptimizer, ContextOptimizerOptions, Error, History, HistoryWrite, Message, ToolResult,
    spill::{MemorySpillStore, MemorySpillStoreLimits, SpillContext, SpillStore},
};
use serde_json::{Value, json};
use std::sync::Arc;

fn log() -> String {
    "build \u{e000}\u{e000}📜\n".repeat(300) + "FAIL file.ts:2\nexit 1"
}

fn journal() -> Result<History, Error> {
    let mut journal = History::new(Default::default())?;
    for name in ["dump", "read_tool_output"] {
        journal.append(HistoryWrite::tool_call(name, name, "{}"))?;
        journal.append(HistoryWrite::tool_result(name, name, name, ToolResult::text(log())?)?)?;
    }
    Ok(journal)
}

mod optimizer_trace;
fn rows(messages: &[Arc<Message>]) -> Vec<String> {
    optimizer_trace::state(messages)
}

async fn project(
    optimizer: &ContextOptimizer,
    journal: &History,
    messages: &[Arc<Message>],
) -> Result<Vec<String>, Error> {
    Ok(rows(&optimizer.prepare(journal, messages, Cancel::new()).await?))
}

#[tokio::test]
async fn exposure_counts_and_eviction_match_the_reference() -> Result<(), Box<dyn std::error::Error>> {
    let expected: Value = serde_json::from_str(include_str!("packing.json"))?;
    let store = MemorySpillStore::new(MemorySpillStoreLimits {
        max_entries: 1,
        ..Default::default()
    })?;
    let optimizer = ContextOptimizer::new(
        store.clone(),
        ContextOptimizerOptions {
            observation_threshold_bytes: 600,
            summary_bytes: 300,
            full_requests: 1,
            ..Default::default()
        },
    )?;
    let journal = journal()?;
    let raw: Vec<_> = journal.messages().cloned().collect();
    let prepare = || project(&optimizer, &journal, &raw);
    let mut answers = vec![prepare().await?];
    optimizer.checkpoint(raw.get(1..).ok_or("suffix")?);
    answers.push(prepare().await?);
    optimizer.checkpoint(&raw);
    answers.push(prepare().await?);
    answers.push(prepare().await?);
    store
        .save(
            "different".into(),
            SpillContext {
                tool_name: "tick".into(),
                call_id: "tick".into(),
            },
        )
        .await?;
    answers.push(prepare().await?);
    optimizer.dispose();
    let original: Vec<_> = journal.messages().cloned().collect();
    assert_eq!(
        json!({"answers":answers,"metrics":optimizer.metrics(),"raw":rows(&original)}),
        expected
    );
    Ok(())
}
