//! Saturation of the billed amount and of reported counters are independent diagnostics.
use ai_agent_sdk::{Agent, Chunk, Finish, ModelRequest, tool};
use futures_util::stream;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};

type Test = Result<(), Box<dyn std::error::Error>>;

#[tokio::test]
async fn paid_calls_report_both_overflows() -> Test {
    let data: Value = serde_json::from_str(include_str!("limit_decisions.json"))?;
    let started = AtomicBool::new(false);
    let provider = move |_: ModelRequest| {
        let chunks = if started.swap(true, Ordering::Relaxed) {
            vec![
                Chunk::text_end(0, "ok"),
                Chunk::usage(5, 2),
                Chunk::Finish(Finish::Stop),
            ]
        } else {
            vec![
                Chunk::tool_call(0, "id", "t", json!({})),
                Chunk::usage(9_007_199_254_740_989, 1),
                Chunk::Finish(Finish::ToolCalls),
            ]
        };
        stream::iter(chunks.into_iter().map(Ok))
    };
    let response = Agent::builder("a")
        .instructions("test")
        .model("p", "gpt-6-luna")
        .compaction(None)
        .tool(tool("t", "t", json!({"type":"object"}), |_: Value, _| async {
            Ok("ok")
        }))
        .build()?
        .session()
        .model_provider("p", provider)
        .open()?
        .run("go")
        .await?;
    let report = &response.report;
    let actual = json!({"authoritative":report.authoritative, "errors":report.error_codes});
    assert_eq!(Some(&actual), data.get("overflow"));
    Ok(())
}
