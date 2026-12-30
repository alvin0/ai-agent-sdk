//! The optimizer affects model requests only. Its archive receives the original journal.
use ai_agent_sdk::{
    ArchiveRequest, Cancel, ContextMilestone, ContextOptimizer, ContextOptimizerOptions, Error, History, HistoryWrite,
    Message, spill::MemorySpillStore,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test = Result<(), Box<dyn std::error::Error>>;

fn history(key: &str) -> Result<History, Error> {
    let mut history = History::new(Default::default())?;
    history.append(HistoryWrite::user(key, "goal"))?;
    history.append(HistoryWrite::user("a", "data".repeat(250)))?;
    history.append(HistoryWrite::user("b", "task".repeat(250)))?;
    history.append(HistoryWrite::user("c", "keep"))?;
    Ok(history)
}

fn add(owner: &ContextOptimizer, id: &str, seq: u32, cost: f64) -> Result<(), Error> {
    owner.complete_milestone(ContextMilestone {
        id: id.into(),
        summary: "resolved".into(),
        through_seq: seq,
        remaining_turns: 3,
        compaction_cost: cost,
        history_token_cost: None,
    })
}

fn refused(result: Result<(), Error>) -> Result<String, Error> {
    match result {
        Err(Error::Config { message } | Error::Limit { message, .. } | Error::Host { message }) => Ok(message),
        other => other.and(Err(Error::host("expected refusal"))),
    }
}

fn complete(owner: &ContextOptimizer) -> Result<Vec<String>, Error> {
    add(owner, "future", 6, 0.)?;
    add(owner, "expensive", 2, 9000.)?;
    for (id, seq) in [("lost", 2), ("first", 2), ("overlap", 2), ("second", 3)] {
        add(owner, id, seq, 0.)?;
    }
    Ok(vec![
        refused(add(owner, "lost", 3, 0.))?,
        refused(add(owner, "", 2, 0.))?,
        refused(add(owner, "bad cost", 1, -1.))?,
        refused(add(owner, "zero", 0, 0.))?,
    ])
}

fn archive(records: Arc<Mutex<Vec<Value>>>, work: ArchiveRequest) -> Result<(), Error> {
    let raw = History::from_snapshot(work.snapshot, Default::default())?;
    let count = raw.entries().count();
    let id = work.milestone.id;
    records
        .lock()
        .map_err(|_| Error::host("lost archive"))?
        .push(json!([id, count, work.cancel.reason().is_some()]));
    if id == "lost" {
        return Err(Error::host("storage full"));
    }
    Ok(())
}

fn describe(messages: &[Arc<Message>]) -> Value {
    let rows: Vec<Vec<String>> = messages
        .iter()
        .map(|message| {
            message
                .content
                .iter()
                .map(|block| {
                    let body = block.fields.get("text").and_then(Value::as_str).unwrap_or_default();
                    body.chars().take(40).collect()
                })
                .collect()
        })
        .collect();
    json!(rows)
}

async fn check(owner: &ContextOptimizer, cases: &Value, journal: &History) -> Test {
    let raw: Vec<_> = journal.messages().cloned().collect();
    let mut redacted = raw.clone();
    let row = redacted.get_mut(1).ok_or("second message")?;
    Arc::make_mut(row).content = Message::user_text("a", "redacted").content;
    for (key, messages) in [
        ("first", &raw),
        ("repeated", &raw),
        ("changed", &redacted),
        ("again", &raw),
    ] {
        let output = owner.prepare(journal, messages, Cancel::new()).await?;
        assert_eq!(cases.get(key), Some(&describe(&output)), "{key}");
    }
    let other = history("new")?;
    let alt: Vec<_> = other.messages().cloned().collect();
    let error = owner.prepare(&other, &alt, Cancel::new()).await.err().ok_or("scope")?;
    assert_eq!(cases.get("other"), Some(&json!(error.to_string())));
    Ok(())
}

#[tokio::test]
async fn milestones_archive_before_replacing_and_respect_redaction() -> Test {
    let cases: Value = serde_json::from_str(include_str!("milestones.json"))?;
    let records = Arc::new(Mutex::new(Vec::new()));
    let sink = records.clone();
    let owner = ContextOptimizer::new(
        MemorySpillStore::new(Default::default())?,
        ContextOptimizerOptions {
            max_milestones: 7,
            ..Default::default()
        },
    )?
    .archive(move |work| {
        let records = sink.clone();
        async move { archive(records, work) }
    });
    let journal = history("goal")?;
    let mut errors = complete(&owner)?;
    check(&owner, &cases, &journal).await?;
    add(&owner, "last", 4, 0.)?;
    errors.push(refused(add(&owner, "future", 6, 0.))?);
    owner.dispose();
    errors.push(refused(add(&owner, "future", 6, 0.))?);
    let messages: Vec<_> = journal.messages().cloned().collect();
    let disposed = owner.prepare(&journal, &messages, Cancel::new()).await?;
    assert_eq!(cases.get("disposed"), Some(&describe(&disposed)));
    assert_eq!(cases.get("errors"), Some(&json!(errors)));
    assert_eq!(
        cases.get("archives"),
        Some(&json!(*records.lock().map_err(|_| "archive")?))
    );
    assert_eq!(cases.get("metrics"), Some(&json!(owner.metrics())));
    Ok(())
}
