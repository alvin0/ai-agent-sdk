//! A replay of the original journal retains the same logical scope.
use ai_agent_sdk::{Cancel, ContextMilestone, ContextOptimizer, Error, History, HistoryWrite, spill::MemorySpillStore};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

fn history(first: &str) -> Result<History, Error> {
    let mut journal = History::new(Default::default())?;
    journal.append(HistoryWrite::user(first, "pin"))?;
    journal.append(HistoryWrite::user("middle", "record".repeat(500)))?;
    journal.append(HistoryWrite::user("last", "last"))?;
    Ok(journal)
}

#[tokio::test]
async fn reusing_a_restored_scope_does_not_rearchive_history() -> Result<(), Box<dyn std::error::Error>> {
    let expected: Value = serde_json::from_str(include_str!("optimizer_restore.json"))?;
    let initial = history("original")?;
    let restored = History::from_snapshot(
        serde_json::from_str(&serde_json::to_string(&initial.snapshot()?)?)?,
        Default::default(),
    )?;
    let counter = Arc::new(AtomicUsize::new(0));
    let archived = counter.clone();
    let owner =
        ContextOptimizer::new(MemorySpillStore::new(Default::default())?, Default::default())?.archive(move |_| {
            archived.fetch_add(1, Ordering::AcqRel);
            std::future::ready(Ok(()))
        });
    owner.complete_milestone(ContextMilestone {
        through_seq: 2,
        id: "one".into(),
        summary: "done".into(),
        remaining_turns: 3,
        compaction_cost: 0.0,
        history_token_cost: None,
    })?;
    let mut projections = vec![];
    for source in [
        &initial,
        &restored,
        &history("other")?,
        &History::new(Default::default())?,
        &restored,
    ] {
        let messages: Vec<_> = source.messages().cloned().collect();
        let value = match owner.prepare(source, &messages, Cancel::new()).await {
            Ok(items) => json!(items.len()),
            Err(Error::Config { message }) => json!(message),
            Err(error) => return Err(error.into()),
        };
        projections.push(value);
    }
    let metrics = owner.metrics();
    owner.dispose();
    assert_eq!(
        expected,
        json!({"metrics":metrics,"archives":counter.load(Ordering::Acquire),
        "projections":projections})
    );
    Ok(())
}
