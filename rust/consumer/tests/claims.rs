//! Results claim their message ID. The call itself owns the tool invocation ID.
use ai_agent_sdk::{Error, History, HistoryWrite, ToolResult};
use serde_json::{Value, json};

fn attempt(history: &mut History, writes: impl IntoIterator<Item = HistoryWrite>) -> Value {
    match history.append_batch(writes) {
        Ok(_) => json!(history.entries().count()),
        Err(error) => json!(error.to_string()),
    }
}

fn reply(id: &str) -> Result<HistoryWrite, Error> {
    HistoryWrite::tool_result(id, "ask", "lookup", ToolResult::text("found")?)
}

#[test]
fn event_ids_follow_journal_claim_order() -> Result<(), Box<dyn std::error::Error>> {
    let expected: Value = serde_json::from_str(include_str!("claims.json"))?;
    let call = |name: &str| HistoryWrite::tool_call("ask", name, "{}");
    let empty = || History::new(Default::default());
    let mut history = empty()?;
    let first = attempt(&mut history, [call("lookup"), reply("one")?, reply("two")?]);
    let mut restored = History::from_snapshot(history.snapshot()?, Default::default())?;
    let second = attempt(&mut restored, [reply("three")?]);
    let duplicate = attempt(&mut restored, [call(" ")]);
    let batch = attempt(&mut empty()?, [call("lookup"), call(" ")]);
    let reused = attempt(&mut empty()?, [reply("same")?, reply("same")?]).is_string();
    let actual = json!({"first":first,"second":second,"duplicate":duplicate,"batch":batch,"reused":reused});
    assert_eq!(actual, expected);
    Ok(())
}
