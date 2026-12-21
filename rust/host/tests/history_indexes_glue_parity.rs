use ai_agent_sdk::core::history::{AssistantToolIdIndex, HistoryIndex};
use serde::Deserialize;
use std::error::Error;

#[derive(Deserialize)]
struct Journal {
    sources: Vec<String>,
    rows: Vec<Row>,
}

#[derive(Deserialize)]
struct Row {
    length: usize,
    from: u32,
    changed: bool,
    unanswered: bool,
}

#[test]
fn replays_typescript_journal_queries() -> Result<(), Box<dyn Error>> {
    let record: Journal = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/history/journal-indexes-glue.json"
    ))?;
    let sources: Vec<_> = record
        .sources
        .iter()
        .map(|source| match source.as_str() {
            "user" => 1,
            "agent-message" => 2,
            "a2a-message" => 3,
            "assistant" => 4,
            _ => 0,
        })
        .collect();
    let mut index = HistoryIndex::default();
    let mut covered = 0;
    for row in record.rows {
        if row.from == 0 {
            index = HistoryIndex::default();
            covered = 0;
        }
        let tail = sources.get(covered..row.length).ok_or("journal range")?;
        let changed = index.record_user_input_range(u32::try_from(covered)?, tail, row.from);
        assert_eq!(changed, Some(row.changed));
        assert_eq!(index.terminal_input_state(true) == 2, row.unanswered);
        covered = row.length;
    }
    Ok(())
}

#[derive(Deserialize)]
struct AssistantIds {
    ids: Vec<String>,
    rows: Vec<Vec<bool>>,
}

#[test]
fn replays_typescript_assistant_id_prefixes() -> Result<(), Box<dyn Error>> {
    let record: AssistantIds = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/history/assistant-tool-ids-glue.json"
    ))?;
    let mut index = AssistantToolIdIndex::default();
    let ids: Vec<Vec<u16>> = record.ids.iter().map(|id| id.encode_utf16().collect()).collect();
    for (position, id) in (1_u32..).zip(&ids) {
        index.record(id, f64::from(position));
    }
    for (position, row) in (0_u32..).zip(record.rows) {
        let snapshot: Vec<_> = ids.iter().map(|id| index.has_at(id, f64::from(position))).collect();
        assert_eq!(snapshot, row);
    }
    Ok(())
}
