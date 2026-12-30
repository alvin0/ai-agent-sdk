//! Check replacement errors at their original position inside a transaction.
use ai_agent_sdk::{History, HistoryWrite};
use serde_json::{Value, json};

#[test]
fn earlier_hidden_targets_take_precedence_over_later_bad_events() -> Result<(), Box<dyn std::error::Error>> {
    let expected: Value = serde_json::from_str(include_str!("visibility.json"))?;
    let mut history = History::new(Default::default())?;
    let user = |id: &str| HistoryWrite::user(id, id);
    history.append(user("a"))?;
    history.append(user("b").replace(1..=1)?)?;
    let mut actual = Vec::new();
    for write in [
        user("c").replace(1..=1)?,
        user("c").replace_targets([1, 2])?,
        user("c").replace(1..=2)?,
    ] {
        let bad = HistoryWrite::tool_call("id", " ", "{}");
        let error = history.append_batch([write, bad]).err().ok_or("invalid batch")?;
        actual.push(json!([
            error.to_string(),
            history.entries().count(),
            history.generation()
        ]));
    }
    assert_eq!(Value::Array(actual), expected);
    Ok(())
}
