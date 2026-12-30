//! Store behavior observed in upgrade-spill-store.spec.ts.
use ai_agent_sdk::{
    Error,
    spill::{MemorySpillStore, MemorySpillStoreLimits, SpillContext, SpillStore, preview_for_spill},
};
use serde_json::{Value, json};

type Test = Result<(), Box<dyn std::error::Error>>;

fn store() -> Result<MemorySpillStore, Error> {
    MemorySpillStore::new(MemorySpillStoreLimits {
        max_entries: 2,
        max_chars: 10,
    })
}

fn source() -> SpillContext {
    SpillContext {
        tool_name: "dump".into(),
        call_id: "c1".into(),
    }
}

async fn compare_pages(fixture: &Value, memory: &MemorySpillStore, key: &str) -> Test {
    let pages = fixture.get("pages").and_then(Value::as_array).ok_or("pages")?;
    assert_eq!(pages.len(), 3);
    for (expected, (offset, limit)) in pages.iter().zip([(1, 3), (0, 0), (100, 3)]) {
        let page = memory.read(key, offset, limit).await?.ok_or("lost the newest entry")?;
        assert_eq!(expected.get("offset"), Some(&json!(page.offset)));
        assert_eq!(expected.get("totalChars"), Some(&json!(page.total_chars)));
        assert_eq!(expected.get("text"), Some(&json!(page.text)));
    }
    Ok(())
}

#[tokio::test]
async fn unicode_pages_and_ecmascript_search_match_the_reference() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("spill-store.json"))?;
    let memory = store()?;
    let payload = "A🚀β\nfoofoo\nbar\nzoox\nfoofoo";
    let record = memory.save(payload.into(), source()).await?;
    assert_eq!(fixture.get("record"), Some(&json!(record)));
    assert_eq!(fixture.get("preview"), Some(&json!(preview_for_spill(payload, 2))));
    let key = &record.locator;
    compare_pages(&fixture, &memory, key).await?;
    let matches = memory.search(key, r"^(foo)\1$", 200).await?;
    assert_eq!(fixture.pointer("/matches/matches"), Some(&json!(matches)));
    assert_eq!(
        fixture.get("one"),
        Some(&json!(memory.search(key, "(?<=zo)o", 1).await?))
    );
    let Err(Error::Tool { message, .. }) = memory.search(key, "[", 1).await else {
        return Err("expected an invalid expression".into());
    };
    assert_eq!(fixture.get("invalid"), Some(&json!(message)));
    let saved = memory.save("second".into(), source()).await?;
    assert_eq!(fixture.get("saved"), Some(&json!(saved)));
    assert!(memory.read(key, 0, 100).await?.is_none());
    assert!(memory.search(key, "[", 1).await?.is_none());
    Ok(())
}

#[tokio::test]
async fn oldest_first_eviction_and_soft_character_limit() -> Test {
    let memory = store()?;
    let first = memory.save("1".into(), source()).await?;
    let second = memory.save("2".into(), source()).await?;
    assert!(memory.read(&first.locator, 0, 100).await?.is_some());
    let third = memory.save("🚀".repeat(9), source()).await?;
    assert!(memory.read(&first.locator, 0, 100).await?.is_none());
    assert!(memory.read(&second.locator, 0, 100).await?.is_some());
    memory.save("34".into(), source()).await?;
    assert!(memory.read(&second.locator, 0, 100).await?.is_none());
    assert!(memory.read(&third.locator, 0, 100).await?.is_none());
    for (max_entries, max_chars) in [(0, 10), (2, 0)] {
        let limits = MemorySpillStoreLimits { max_entries, max_chars };
        assert!(matches!(MemorySpillStore::new(limits), Err(Error::Config { .. })));
    }
    Ok(())
}

#[tokio::test]
async fn search_counts_utf16_units_and_keeps_the_final_empty_line() -> Test {
    let memory = store()?;
    let saved = memory.save("A🚀β\n\n".into(), source()).await?;
    let key = &saved.locator;
    for pattern in ["^....$", "^A🚀β$"] {
        assert_eq!(memory.search(key, pattern, 1).await?, Some(vec!["1: A🚀β".into()]));
    }
    assert_eq!(
        memory.search(key, "^$", 10).await?,
        Some(vec!["2: ".into(), "3: ".into()])
    );
    assert_eq!(memory.search(key, "", 0).await?, Some(Vec::new()));
    Ok(())
}

#[tokio::test]
async fn invalid_pattern_errors_match_the_reference() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("spill-store.json"))?;
    let patterns = fixture.get("patterns").and_then(Value::as_object).ok_or("patterns")?;
    let memory = store()?;
    let saved = memory.save("data".into(), source()).await?;
    let mut actual = serde_json::Map::new();
    for pattern in patterns.keys() {
        let Err(Error::Tool { message, .. }) = memory.search(&saved.locator, pattern, 10).await else {
            return Err(format!("expected an invalid pattern: {pattern}").into());
        };
        actual.insert(pattern.clone(), json!(message));
    }
    assert_eq!(&actual, patterns);
    Ok(())
}
