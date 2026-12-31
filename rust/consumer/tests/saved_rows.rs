//! Reopen the journal data saved with the published TypeScript SDK.
use ai_agent_sdk::{Agent, Chunk, Finish, ModelRequest, SessionSnapshot};
use serde_json::{Value, json};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn input(name: &str) -> Test<Value> {
    let mut cases: Value = serde_json::from_str(include_str!("stored_sessions.json"))?;
    Ok(cases.get_mut(name).ok_or("missing session")?.take())
}

async fn reopen(archive: Value) -> Test<Value> {
    let saved: SessionSnapshot = serde_json::from_value(archive)?;
    let mut session = Agent::builder("saved")
        .model("p", "gpt-6-luna")
        .instructions("Review.")
        .memory(true)
        .build()?
        .session()
        .model_provider("p", |_: ModelRequest| {
            futures_util::stream::iter([
                Ok(Chunk::text_end(0, "again")),
                Ok(Chunk::usage(5, 2)),
                Ok(Chunk::Finish(Finish::Stop)),
            ])
        })
        .restore(saved)?;
    assert_eq!(session.run("continue").await?.text, "again");
    Ok(serde_json::to_value(session.snapshot()?)?)
}

#[tokio::test]
async fn history_extensions_survive_resume_and_replacement() -> Test {
    for (name, path) in [
        ("memory", "/history/entries/0"),
        ("memory", "/history/entries/3/event"),
        ("summary", "/history/entries/8/surfaceOp"),
        ("images", "/history/entries/1/event"),
    ] {
        let mut archive = input(name)?;
        let row = archive
            .pointer_mut(path)
            .and_then(Value::as_object_mut)
            .ok_or("missing archive record")?;
        let extra = json!({"tag":"work","order":[1,2]});
        row.insert("own".into(), extra.clone());
        let id = archive.get("conversationId").cloned();
        let saved = reopen(archive).await?;
        assert_eq!(saved.pointer(&format!("{path}/own")), Some(&extra));
        assert_eq!(saved.get("sessionId").cloned(), id);
    }
    Ok(())
}

#[tokio::test]
async fn memory_fields_are_projected_without_trimming() -> Test {
    let mut archive = input("memory")?;
    let item = archive
        .pointer_mut("/memory/items/0")
        .and_then(Value::as_object_mut)
        .ok_or("saved memory")?;
    let content = json!(" Use pnpm.\n");
    item.insert("content".into(), content.clone());
    item.insert("external".into(), json!(true));
    let saved = reopen(archive).await?;
    assert_eq!(saved.pointer("/memory/items/0/content"), Some(&content));
    assert!(saved.pointer("/memory/items/0/external").is_none());
    Ok(())
}

#[tokio::test]
async fn mismatched_tool_and_compaction_records_fail_at_resume() -> Test {
    let data: Value = serde_json::from_str(include_str!("saved_rows.json"))?;
    for (case, archive, path, invalid) in [
        (
            "wrong",
            "memory",
            "/history/entries/3/event/message/content/0/toolCallId",
            "bad",
        ),
        ("summary", "summary", "/history/entries/7/event/compactionId", "orphan"),
        ("date", "summary", "/history/entries/6/event/at", "yesterday"),
        ("end", "summary", "/history/entries/9/event/compactionId", "orphan"),
    ] {
        let mut saved = input(archive)?;
        *saved.pointer_mut(path).ok_or("field")? = json!(invalid);
        let actual = reopen(saved).await.err().ok_or("accepted")?.to_string();
        let text = data
            .pointer(&format!("/{case}/1"))
            .and_then(Value::as_str)
            .ok_or("fixture")?;
        assert!(actual.contains(text), "{case}: {actual}");
    }
    Ok(())
}

struct Store(
    ai_agent_sdk::MemorySnapshot,
    std::sync::Arc<std::sync::atomic::AtomicBool>,
);

impl ai_agent_sdk::MemoryStore for Store {
    fn load(&self, _: String, _: usize) -> ai_agent_sdk::StoreFuture<'_, Option<ai_agent_sdk::StoredMemory>> {
        Box::pin(async move {
            Ok(Some(ai_agent_sdk::StoredMemory {
                revision: "one".into(),
                snapshot: self.0.clone(),
            }))
        })
    }

    fn commit(&self, _: String, input: ai_agent_sdk::MemoryWrite) -> ai_agent_sdk::StoreFuture<'_, String> {
        Box::pin(async move {
            assert_eq!(input.expected_revision.as_deref(), Some("one"));
            let stored = serde_json::to_value(&input.snapshot).map_err(|_| ai_agent_sdk::Error::host("encode"))?;
            assert_eq!(stored.pointer("/items/0/content"), Some(&json!("  Uses pnpm.\n")));
            self.1.store(true, std::sync::atomic::Ordering::SeqCst);
            Ok("two".into())
        })
    }
}

async fn load_record(mut record: Value, required: bool, expected: &Value) -> Test {
    use ai_agent_sdk::StoreOptions;
    let mut raw = input("memory")?.get("memory").ok_or("memory")?.clone();
    *raw.pointer_mut("/items/0").ok_or("first item")? = record.take();
    let committed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let store = Store(serde_json::from_value(raw)?, committed.clone());
    let mut session = Agent::builder("saved")
        .instructions("Review.")
        .model("p", "gpt-6-luna")
        .memory(true)
        .build()?
        .session()
        .memory_store(
            StoreOptions {
                key: "work".into(),
                required,
                timeout: None,
            },
            store,
        )
        .model_provider("p", |_| {
            ai_agent_sdk::model_stream([
                Chunk::text_end(0, "ok"),
                Chunk::usage(5, 2),
                Chunk::Finish(Finish::Stop),
            ])
        })
        .open()?;
    let result = session.run("go").await;
    if let Some(code) = expected.get("code") {
        assert_eq!(code, "MEMORY_LOAD_FAILED");
        assert!(result.is_err());
    } else {
        assert_eq!(expected.get("text"), Some(&json!(result?.text)));
    }
    let wrote = committed.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(wrote, expected.pointer("/commits/0").is_some());
    Ok(())
}

#[tokio::test]
async fn loaded_records_keep_spaces_and_reject_bad_identifiers_and_dates() -> Test {
    let data: Value = serde_json::from_str(include_str!("memory_load.json"))?;
    let stamp = "2026-12-31T10:00:00.000Z";
    for (case, key, value) in [
        ("literal", "content", "  Uses pnpm.\n"),
        ("invalid", "id", "bad id"),
        ("disabled", "id", "bad id"),
        ("time", "updatedAt", "2026-12-31T10:00:00Z"),
        ("empty", "content", "\t "),
        ("tooLong", "content", "x".repeat(65_537).as_str()),
    ] {
        let mut record = json!({"id":"fact","content":"ok","kind":"fact","createdAt":stamp,"updatedAt":stamp});
        *record.get_mut(key).ok_or("field")? = json!(value);
        load_record(record, case != "disabled", data.get(case).ok_or("case")?).await?;
    }
    Ok(())
}

mod login_home;

#[tokio::test]
async fn resolve_saved_skill_under_configured_roots_and_check_revision() -> Test {
    use ai_agent_sdk::skills::{FileReference, FileSystemSkills};
    use std::{
        fs,
        time::{Duration, UNIX_EPOCH},
    };
    let root = login_home::Home::create()?;
    let directory = root.0.join("review");
    fs::create_dir(&directory)?;
    let path = directory.join("SKILL.md");
    let text = "---\nname: review\ndescription: Review a change.\n---\n# Review\nCheck the source.\n";
    fs::write(&path, text)?;
    fs::File::options()
        .write(true)
        .open(&path)?
        .set_modified(UNIX_EPOCH + Duration::from_secs(1_700_000_000))?;
    let provider = FileSystemSkills::new(root.0.clone(), "project-agents")?;
    let saved = input("skill")?;
    let mut value = saved.pointer("/skills/activated/0").ok_or("activation")?.clone();
    *value.pointer_mut("/locator/directory").ok_or("dir")? = json!(directory);
    *value.pointer_mut("/locator/skillFile").ok_or("file")? = json!(path);
    let reference: FileReference = serde_json::from_value(value.clone())?;
    assert_eq!(reference.id(), "review");
    assert_eq!(reference.source(), "project-agents");
    assert_eq!(reference.provider(), "filesystem");
    let item = provider.resolve(&reference).await?.ok_or("unresolved")?;
    let skill = provider.load(&item).await?.ok_or("unavailable")?;
    assert!(skill.instructions.contains("Check the source."));
    assert_eq!(item.reference(), &reference);
    *value.pointer_mut("/locator").ok_or("locator")? = json!({
        "directory":directory, "skillFile":path,
        "revision":{"modifiedMs":1_700_000_000_000_u64,"sizeBytes":text.len()}
    });
    let reversed = serde_json::from_value(value)?;
    assert_eq!(reference, reversed);
    assert!(provider.resolve(&reversed).await?.is_some());
    let denied = provider.clone().allowed(Vec::new());
    assert!(denied.resolve(&reference).await?.is_none());
    fs::write(path, format!("{text}Updated.\n"))?;
    assert!(provider.resolve(&reference).await?.is_none());
    Ok(())
}

#[test]
fn application_fields_survive_image_pruning_and_count_toward_limits() -> Test {
    use ai_agent_sdk::{Error, History, HistoryLimits, ImagePersistence, ImageRetention};
    let data: Value = serde_json::from_str(include_str!("saved_rows.json"))?;
    let mut history = input("images")?.get("history").ok_or("journal")?.clone();
    let row = history
        .pointer_mut("/entries/1")
        .and_then(Value::as_object_mut)
        .ok_or("row")?;
    row.insert("owner".into(), json!("a"));
    let event = row.get_mut("event").and_then(Value::as_object_mut).ok_or("event")?;
    event.insert("imageKey".into(), json!("a.png"));
    let retention = ImageRetention::new(0).persist(ImagePersistence::DropPruned);
    let restored =
        History::restore_with_images(serde_json::from_value(history.clone())?, Default::default(), retention)?;
    let result = serde_json::to_value(restored.snapshot()?)?;
    let fields = history
        .pointer_mut("/entries/1")
        .and_then(Value::as_object_mut)
        .ok_or("row")?;
    fields.insert("label".into(), json!("n".repeat(1024)));
    let limits = HistoryLimits {
        max_entry_bytes: Some(1024),
        ..Default::default()
    };
    let Err(Error::Limit { message, .. }) = History::from_snapshot(serde_json::from_value(history)?, limits) else {
        return Err("missing byte limit".into());
    };
    let actual = json!({"owner": result.pointer("/entries/1/owner"), "key":result.pointer("/entries/1/event/imageKey"),
        "image": result.to_string().contains("YQ=="), "limit":message});
    assert_eq!(data.get("retained"), Some(&actual));
    Ok(())
}
