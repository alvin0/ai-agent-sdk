//! Applying a policy on restore checks storage limits against the pruned content.
use ai_agent_sdk::{
    Error, History, HistoryLimits, HistoryWrite, Image, ImagePersistence, ImageRetention, ImageRetentionMetrics,
    Message,
};
use serde_json::{Value, json};

type Test = Result<(), Box<dyn std::error::Error>>;

fn journal(source: &[&str]) -> Result<History, Error> {
    let mut history = History::new(Default::default())?;
    let content = source.iter().map(|data| Image::base64("image/png", *data).into());
    history.append(HistoryWrite::assistant(Message::assistant(
        "a",
        "p",
        "gpt-6-luna",
        content,
    )))?;
    Ok(history)
}

fn view(history: &History) -> Result<Value, Error> {
    let policy = history
        .image_retention_policy()
        .map(|policy| json!([policy.keep_latest(), policy.persistence()]));
    let messages: Vec<_> = history.messages().map(|m| &m.content).collect();
    Ok(json!({"policy":policy,"stats":history.image_retention_stats()?,"messages":messages}))
}

fn drop_pruned(keep: u32) -> ImageRetention {
    ImageRetention::new(keep).persist(ImagePersistence::DropPruned)
}

#[test]
fn configured_restore_keeps_request_and_persistence_counts_separate() -> Test {
    let expected: Value = serde_json::from_str(include_str!("retained.json"))?;
    let mut source = journal(&["YQ==", "Yg=="])?;
    source.record_image_retention(ImageRetentionMetrics {
        images_pruned: 10,
        bytes_saved: 100,
    })?;
    assert_eq!(expected.get("before"), Some(&view(&source)?));
    let mut working = History::restore_with_images(source.snapshot()?, Default::default(), drop_pruned(1))?;
    working.record_image_retention(ImageRetentionMetrics {
        images_pruned: 2,
        bytes_saved: 20,
    })?;
    assert_eq!(expected.get("after"), Some(&view(&working)?));
    working.configure_image_retention(drop_pruned(0))?;
    assert_eq!(expected.get("again"), Some(&view(&working)?));
    assert_eq!(expected.get("source"), Some(&view(&source)?));
    Ok(())
}

#[test]
fn the_destination_byte_budget_applies_after_image_pruning() -> Test {
    let expected: Value = serde_json::from_str(include_str!("retained.json"))?;
    let original = journal(&[&"YWFh".repeat(1000)])?.snapshot()?;
    let limits = HistoryLimits {
        max_entry_bytes: Some(1024),
        max_bytes: Some(1024),
        ..Default::default()
    };
    let pruned = History::restore_with_images(original.clone(), limits.clone(), drop_pruned(0))?;
    assert_eq!(expected.get("projected"), Some(&view(&pruned)?));
    let result = History::restore_with_images(original, limits, ImageRetention::new(0));
    let Err(Error::Limit { message, .. }) = result else {
        return Err("oversized entry accepted".into());
    };
    assert_eq!(expected.get("error"), Some(&json!(message)));
    Ok(())
}
