//! A partial provider stream followed by another provider's total-only charge.
use ai_agent_sdk::{Agent, Chunk, Error, Finish, Limits, ModelRequest, Runtime, Usage, tool};
use futures_util::stream;
use serde_json::{Value, json};

#[tokio::test]
async fn keep_previous_provider_bills_before_dispatching_a_tool() -> Result<(), Box<dyn std::error::Error>> {
    let mut progress = Usage::default();
    progress.input_tokens = Some(100);
    let mut total = Usage::default();
    total.total_tokens = Some(220);
    let runtime = Runtime::builder()
        .model_provider("first", move |_: ModelRequest| {
            stream::iter([
                Ok(Chunk::UsageProgress(progress)),
                Err(Error::model("TRANSPORT", "offline")),
            ])
        })
        .model_provider("backup", move |_: ModelRequest| {
            stream::iter([
                Ok(Chunk::tool_call(0, "a", "t", json!({}))),
                Ok(Chunk::Usage(total)),
                Ok(Chunk::Finish(Finish::ToolCalls)),
            ])
        })
        .failover("pool", [("first", "gpt-6-luna"), ("backup", "gpt-6-luna")])
        .build()?;
    let agent = Agent::builder("support")
        .model("pool", "gpt-6-luna")
        .instructions("Help.")
        .tool(tool("t", "t", json!({"type":"object"}), |_: Value, _| async { Ok(1) }))
        .build()?;
    let mut session = runtime
        .session(&agent)
        .limits(Limits {
            total_tokens: Some(250),
            ..Default::default()
        })
        .open()?;
    let result = session.run("check").await;
    let report = session.last_report().ok_or("missing report")?;
    runtime.close(std::time::Duration::from_secs(1)).await;
    let rows: Value = serde_json::from_str(include_str!("attempt_budget.json"))?;
    let expected = rows
        .get("rows")
        .and_then(Value::as_array)
        .and_then(|r| r.iter().find(|row| row.get("mode") == Some(&json!("failover"))))
        .ok_or("row")?;
    assert_eq!(
        Some(json!(report.budget_tokens)),
        expected.get("budget").cloned(),
        "{report:?}"
    );
    assert_eq!(Some(json!(report.tool_calls)), expected.get("executed").cloned());
    assert_eq!(result?.reason.kind(), "budget-exhausted");
    Ok(())
}
