//! Standalone projection preserves sparse positions without requiring a second history.
use ai_agent_sdk::{History, HistoryEntry, HistoryWrite, project_history_surface, project_messages};
use serde_json::{Value, json};
use std::sync::Arc;

fn project(entries: &[HistoryEntry]) -> Value {
    let surface = project_history_surface(entries);
    let messages = project_messages(entries);
    assert_eq!(surface.len(), messages.len());
    for (row, message) in surface.iter().zip(&messages) {
        assert!(Arc::ptr_eq(row.message, message));
    }
    let seq = surface.iter().map(|item| item.seq).collect::<Vec<_>>();
    let messages = messages.iter().map(|m| &m.content).collect::<Vec<_>>();
    json!({"seq":seq,"messages":messages})
}

#[test]
fn sparse_projection_reuses_the_surface_replay_plan() -> Result<(), Box<dyn std::error::Error>> {
    let expected: Value = serde_json::from_str(include_str!("projection.json"))?;
    let mut history = History::new(Default::default())?;
    let user = |text: &str| HistoryWrite::user(text, text);
    let rows = history.append_batch([
        user("a"),
        user("b"),
        user("c"),
        user("d"),
        user("joined").replace_targets([1, 3])?,
        user("merged").replace(2..=4)?,
    ])?;
    let prefix = rows.get(..4).ok_or("prefix")?;
    let sparse = rows.get(2..5).ok_or("sparse")?;
    assert_eq!(
        json!([project(prefix), project(sparse), project(rows), project(&[])]),
        expected
    );
    Ok(())
}
