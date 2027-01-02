//! Check model-facing text boundaries against the standalone compactor.
use ai_agent_sdk::{
    Agent, Chunk, Compaction, ContentBlock, Error, Finish, History, HistoryWrite, Message, ModelRequest, ToolResult,
    model_stream,
};
use serde_json::{Value, json};
use std::time::Duration;

fn journal() -> Result<History, Error> {
    let mut history = History::new(Default::default())?;
    history.append(HistoryWrite::user("goal", "remember ".repeat(200)))?;
    let call = ContentBlock::tool_call("read", "read", json!({}));
    history.append(HistoryWrite::assistant(Message::assistant("asks", "p", "test", [call])))?;
    let text = format!("{}🌍", "📚ab".repeat(300));
    history.append(HistoryWrite::tool_result(
        "result",
        "read",
        "read",
        ToolResult::text(text)?,
    )?)?;
    history.append(HistoryWrite::user("last", "last"))?;
    Ok(history)
}

async fn exercise(max_tool_result_chars: u64) -> Result<Vec<String>, Error> {
    let mut history = journal()?;
    let policy = Compaction {
        auto: false,
        max_input_tokens: Some(100),
        retain_tokens: Some(100),
        max_tool_result_chars,
        compaction_retries: 0,
        ..Default::default()
    };
    let mut compact = Agent::builder("a")
        .model("p", "test")
        .instructions("x")
        .context_window(32000)
        .memory(false)
        .compaction(Some(policy))
        .build()?
        .session()
        .model_provider("p", |_: ModelRequest| {
            model_stream([
                Chunk::text_end(0, "done"),
                Chunk::usage(5, 2),
                Chunk::Finish(Finish::Stop),
            ])
        })
        .context_compactor()?;
    compact.compact_now(&mut history, &[], Duration::from_secs(5)).await?;
    Ok(history
        .messages()
        .flat_map(|m| &m.content)
        .filter(|block| block.kind == "tool-result")
        .filter_map(|block| block.fields.get("content").and_then(Value::as_array))
        .flatten()
        .filter_map(|block| block.get("text").and_then(Value::as_str).map(str::to_owned))
        .collect())
}

#[tokio::test]
async fn compaction_preserves_unicode_at_both_edges() -> Result<(), Box<dyn std::error::Error>> {
    let expected: Value = serde_json::from_str(include_str!("compaction_prune_width.json"))?;
    assert_eq!(expected, json!([exercise(7).await?, exercise(49).await?]));
    Ok(())
}
