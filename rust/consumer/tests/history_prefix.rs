//! A fork can inherit a tool group only after its last result.
use ai_agent_sdk::{Agent, Chunk, Error, Finish, History, HistoryWrite, ModelRequest, Session, tool};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
type Test = Result<(), Box<dyn std::error::Error>>;

fn open() -> Result<Session, Error> {
    let lookup = tool("lookup", "lookup", json!({"type":"object"}), |_: Value, _| async {
        Ok("found".to_string())
    });
    let first = AtomicBool::new(true);
    Agent::builder("a")
        .model("p", "gpt-6-luna")
        .instructions("x")
        .tool(lookup)
        .memory(false)
        .compaction(None)
        .build()?
        .session()
        .model_provider("p", move |_: ModelRequest| {
            let chunks = if first.swap(false, Ordering::SeqCst) {
                vec![
                    Chunk::tool_call(0, "one", "lookup", json!({})),
                    Chunk::tool_call(1, "two", "lookup", json!({})),
                    Chunk::usage(5, 2),
                    Chunk::Finish(Finish::ToolCalls),
                ]
            } else {
                vec![
                    Chunk::text_start(0),
                    Chunk::delta(0, "done"),
                    Chunk::text_end(0, "done"),
                    Chunk::usage(5, 2),
                    Chunk::Finish(Finish::Stop),
                ]
            };
            futures_util::stream::iter(chunks.into_iter().map(Ok))
        })
        .open()
}

#[tokio::test]
async fn a_partial_tool_group_stays_out_of_the_completed_prefix() -> Test {
    let expected: Value = serde_json::from_str(include_str!("prefix.json"))?;
    let mut session = open()?;
    let mut run = session.stream("query");
    let mut events = Vec::new();
    while let Some(event) = run.next().await {
        events.push(event?.kind().to_string());
    }
    let answer = run.finish().await?;
    assert_eq!(answer.reason.kind(), "completed");
    let mut journal = History::new(Default::default())?;
    let mut cuts = Vec::new();
    for entry in session.history_entries() {
        journal.append(HistoryWrite::from_entry(entry))?;
        cuts.push(json!([entry.kind(), journal.completed_prefix().len()]));
    }
    let report = answer.report;
    let actual = json!({"status":"success","tokens":report.usage.total_tokens,"calls":report.model_calls,
        "attempts":report.attempts.len(),"cuts":cuts,"events":events});
    assert_eq!(expected, actual);
    Ok(())
}
