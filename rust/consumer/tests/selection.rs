//! History must preserve an explicit selection's source span through persistence.
use ai_agent_sdk::{History, HistoryWrite};
use serde_json::{Value, json};

fn apply(end: u32, targets: [u32; 2]) -> Result<Value, Box<dyn std::error::Error>> {
    let mut history = History::new(Default::default())?;
    history.append_batch(
        ["a", "b", "c", "d"]
            .into_iter()
            .map(|name| HistoryWrite::user(name, name)),
    )?;
    let selected = HistoryWrite::user("e", "e").replace_within(1..=end, targets)?;
    if let Err(error) = history.append(selected) {
        return Ok(json!([error.to_string(), history.entries().count()]));
    }
    let restored = History::from_snapshot(history.snapshot()?, Default::default())?;
    let op = &restored.entries().next_back().ok_or("no replacement")?.surface_op;
    let visible = restored.surface().map(|row| row.seq.value()).collect::<Vec<_>>();
    Ok(json!([op, visible]))
}

#[test]
fn sparse_writes_keep_the_given_span_and_target_order() -> Result<(), Box<dyn std::error::Error>> {
    let recorded: Value = serde_json::from_str(include_str!("selection.json"))?;
    assert_eq!(
        json!([apply(4, [3, 2])?, apply(2, [3, 2])?, apply(4, [2, 2])?]),
        recorded
    );
    Ok(())
}
