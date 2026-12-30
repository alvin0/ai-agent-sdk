//! Appending a rejected batch consumes neither capacity nor durable sequence numbers.
use ai_agent_sdk::{Error, History, HistoryLimits, HistorySnapshot, HistoryWrite};
use serde_json::{Value, json};

fn collect(history: &History) -> Value {
    let visible: Vec<_> = history
        .surface()
        .map(|node| json!([node.seq, node.message.content]))
        .collect();
    let entries: Vec<_> = history
        .entries()
        .map(|entry| json!([entry.seq, entry.surface_op]))
        .collect();
    json!({"visible":visible,"entries":entries,"generation":history.generation()})
}

fn user(text: &str) -> HistoryWrite {
    HistoryWrite::user(text, text)
}

fn limit(error: Error) -> Result<String, Error> {
    match error {
        Error::Limit { code, message } if code == "HISTORY_LIMIT" => Ok(message),
        other => Err(other),
    }
}

#[test]
fn atomic_replacement_and_restore_match_the_reference() -> Result<(), Box<dyn std::error::Error>> {
    let expected: Value = serde_json::from_str(include_str!("journal.json"))?;
    let limits = HistoryLimits {
        max_entries: Some(8),
        max_entry_bytes: Some(400),
        ..HistoryLimits::default()
    };
    let mut history = History::new(limits.clone())?;
    history.append_batch(["one", "two", "three", "four"].map(user))?;
    assert_eq!(expected.get("before"), Some(&collect(&history)));
    history.append(user("first and third").replace_targets([1, 3])?)?;
    assert_eq!(expected.get("selected"), Some(&collect(&history)));
    let saved: HistorySnapshot = serde_json::from_str(&serde_json::to_string(&history.snapshot()?)?)?;
    let mut restored = History::from_snapshot(saved.clone(), limits)?;
    restored.append(user("remaining").replace(2..=4)?)?;
    assert_eq!(expected.get("replaced"), Some(&collect(&restored)));
    let large = restored
        .append_batch([user("small"), user(&"a".repeat(500))])
        .err()
        .ok_or("large")?;
    assert_eq!(expected.get("large"), Some(&json!(limit(large)?)));
    let hidden = restored.append(user("missing").replace(1..=1)?).err().ok_or("hidden")?;
    assert_eq!(expected.get("hidden"), Some(&json!(hidden.to_string())));
    assert_eq!(expected.get("seq"), Some(&json!(restored.append(user("next"))?)));
    let small = HistoryLimits {
        max_entries: Some(4),
        ..HistoryLimits::default()
    };
    let count = History::from_snapshot(saved, small).err().ok_or("count")?;
    assert_eq!(expected.get("count"), Some(&json!(limit(count)?)));
    assert_eq!(expected.get("final"), Some(&collect(&restored)));
    assert_eq!(expected.get("original"), Some(&collect(&history)));
    Ok(())
}

#[test]
fn rejected_batches_preserve_generation_and_next_sequence() -> Result<(), Box<dyn std::error::Error>> {
    let expected: Value = serde_json::from_str(include_str!("journal-rejected.json"))?;
    let mut history = History::new(Default::default())?;
    history.append(HistoryWrite::user("known", "original"))?;
    history.append(user("next"))?;
    let known = HistoryWrite::from_entry(history.entries().next().ok_or("original")?);
    let duplicate = history.append_batch([user("staged"), known]).err().ok_or("duplicate")?;
    assert_eq!(expected.get("duplicate"), Some(&json!(duplicate.to_string())));
    let repeated = user("repeat")
        .replace_targets([1, 1])
        .and_then(|write| history.append(write));
    assert_eq!(
        expected.get("repeated"),
        Some(&json!(repeated.err().ok_or("targets")?.to_string()))
    );
    let future = history.append(user("future").replace(1..=3)?).err().ok_or("future")?;
    assert_eq!(expected.get("future"), Some(&json!(future.to_string())));
    let seq = history.append(user("merged").replace_targets([2, 1])?)?;
    assert_eq!(expected.get("seq"), Some(&json!(seq)));
    let actual = collect(&history);
    for key in ["visible", "entries", "generation"] {
        assert_eq!(expected.get(key), actual.get(key));
    }
    Ok(())
}
