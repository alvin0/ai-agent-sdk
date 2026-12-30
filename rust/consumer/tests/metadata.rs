//! Detached compaction transactions are admitted exactly like 0.1.19 history entries.
use ai_agent_sdk::{
    CompactionBackoff, CompactionStatus, CompactionTrigger, EndRecord, Error, History, HistoryEvent, HistoryWrite,
    Message, SummaryRecord, Usage,
};
use serde_json::{Value, json};
use std::sync::Arc;
type Test = Result<(), Box<dyn std::error::Error>>;
const AT: &str = "2024-02-29T00:00:00.000Z";

fn initial() -> Result<History, Error> {
    let mut history = History::new(Default::default())?;
    history.append(HistoryWrite::user("1", "remember"))?;
    let blocks = Message::user_text("source", "remember").content;
    history.append(HistoryWrite::new(HistoryEvent::Assistant {
        message: Arc::new(Message::assistant("2", "p", "gpt-6-luna", blocks)),
        interrupted: Some(true),
        omitted_images: Some(2),
        usage: Some(Box::new(Usage::new(5, 0))),
    }))?;
    Ok(history)
}

fn start(id: &str, at: &str) -> HistoryEvent {
    HistoryEvent::CompactionStart {
        compaction_id: id.into(),
        trigger: CompactionTrigger::Pressure,
        at: at.into(),
    }
}

fn prune(original_seq: u32, after: u32) -> HistoryEvent {
    HistoryEvent::CompactionPrune {
        call_id: "call".into(),
        original_seq,
        chars_before: 500,
        chars_after: after,
    }
}

fn summary(after: u64, shadowed_seqs: Vec<u32>) -> HistoryEvent {
    let mut usage = Usage::new(0, 2);
    usage.cache_read_tokens = Some(6);
    usage.total_tokens = Some(9);
    HistoryEvent::CompactionSummary(SummaryRecord {
        compaction_id: "k".into(),
        summary: "saved".into(),
        shadowed_seqs,
        estimated_tokens_before: 800,
        estimated_tokens_after: after,
        provider: "p".into(),
        model: "gpt-6-luna".into(),
        usage: Some(Box::new(usage)),
    })
}

fn completed(cooldown: u32) -> HistoryEvent {
    HistoryEvent::CompactionEnd(EndRecord {
        compaction_id: "k".into(),
        status: CompactionStatus::Completed,
        at: AT.into(),
        threshold_tokens: Some(700),
        estimated_non_compactable_tokens: Some(30),
        backoff_reason: Some(CompactionBackoff::LowSavings),
        cooldown_steps: Some(cooldown),
        error: None,
    })
}

fn failed(id: &str, threshold_tokens: Option<u64>) -> HistoryEvent {
    HistoryEvent::CompactionEnd(EndRecord {
        compaction_id: id.into(),
        status: CompactionStatus::Failed,
        at: AT.into(),
        threshold_tokens,
        estimated_non_compactable_tokens: None,
        backoff_reason: None,
        cooldown_steps: None,
        error: Some("failed".into()),
    })
}

fn entries(history: &History) -> Vec<Value> {
    history
        .entries()
        .skip(1)
        .map(|row| {
            let mut value = json!(row.event());
            if let Some(fields) = value.as_object_mut() {
                fields.remove("message");
            }
            value
        })
        .collect()
}

#[test]
fn all_checkpoint_events_survive_restore_and_separate_batches() -> Test {
    let expected: Value = serde_json::from_str(include_str!("metadata.json"))?;
    let mut history = initial()?;
    history.append(HistoryWrite::new(start("k", AT)))?;
    let writes = [
        prune(1, 10),
        summary(300, vec![1]),
        completed(4),
        start("f", AT),
        failed("f", None),
    ];
    history.append_batch(writes.map(HistoryWrite::new))?;
    let mut restored = History::from_snapshot(history.snapshot()?, Default::default())?;
    assert_eq!(expected.get("entries"), Some(&json!(entries(&restored))));
    let error = restored
        .append(HistoryWrite::new(start("k", AT)))
        .err()
        .ok_or("duplicate admitted")?;
    assert_eq!(error.to_string(), "duplicate compaction id 'k'");
    Ok(())
}

fn reject(events: Vec<HistoryEvent>) -> Result<Value, Error> {
    let mut history = initial()?;
    let error = history
        .append_batch(events.into_iter().map(HistoryWrite::new))
        .err()
        .ok_or_else(|| Error::host("invalid write accepted"))?;
    let row = json!([error.to_string(), history.entries().count(), history.generation()]);
    assert_eq!(history.append(HistoryWrite::new(start("k", AT)))?, 3);
    Ok(row)
}

#[test]
fn invalid_metadata_rolls_back_the_whole_transaction() -> Test {
    let expected: Value = serde_json::from_str(include_str!("metadata.json"))?;
    let a = || start("k", AT);
    let b = || summary(300, vec![1]);
    let c = || completed(4);
    let blank = HistoryEvent::ToolCall {
        call_id: "c".into(),
        name: " ".into(),
        raw_arguments: "{}".into(),
    };
    let invalid = [
        vec![b()],
        vec![a(), a()],
        vec![c()],
        vec![a(), c()],
        vec![a(), b(), b()],
        vec![a(), b(), c(), c()],
        vec![a(), b(), c(), b()],
        vec![a(), summary(801, vec![1])],
        vec![start("k", "2024-02-31T00:00:00.000Z")],
        vec![a(), summary(300, vec![3])],
        vec![a(), summary(300, vec![1, 1])],
        vec![a(), b(), completed(0)],
        vec![prune(3, 10)],
        vec![prune(1, 501)],
        vec![a(), failed("k", Some(20))],
        vec![blank],
    ];
    let errors = invalid.into_iter().map(reject).collect::<Result<Vec<_>, _>>()?;
    assert_eq!(expected.get("errors"), Some(&json!(errors)));
    Ok(())
}

#[test]
fn admitted_timestamps_are_exact_canonical_dates() -> Test {
    let expected: Value = serde_json::from_str(include_str!("metadata.json"))?;
    let mut results = Vec::new();
    for text in [
        "2024-01-01",
        "-000001-01-01T00:00:00.000Z",
        "+010000-01-01T00:00:00.000Z",
        "+275760-09-13T00:00:00.000Z",
        "+275760-09-13T00:00:00.001Z",
        " ",
    ] {
        let mut history = initial()?;
        let result = history.append(HistoryWrite::new(start("k", text)));
        results.push(match result {
            Err(error) => json!([error.to_string(), history.entries().count(), history.generation()]),
            Ok(_) => Value::Null,
        });
    }
    assert_eq!(expected.get("dates"), Some(&json!(results)));
    Ok(())
}
