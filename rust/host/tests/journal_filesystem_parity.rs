use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortSignal, Host, HostError, bridge::callback_error},
        observability::companion::{dispatch, filesystem::run, runtime_journal::Journal},
    },
};
use serde_json::{Value, json};
use std::{error::Error, path::PathBuf};

type TestResult = Result<(), Box<dyn Error>>;

#[tokio::test(flavor = "current_thread")]
async fn replays_typescript_journal_filesystem_outcomes() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/observability-companions/journal-filesystem.json"
    ))?;
    let temporary = Temporary::create()?;
    let host = TokioHost::new()?;
    let signal = AbortSignal::default();
    let expected = field(&fixture, "expected");
    let target = field(&fixture, "target");
    let segment = field(&fixture, "segment");

    let requested = temporary.0.join("new").join("journal");
    let root = run("journal.fs.root", &host, &json!(requested), &signal).await?;
    assert_eq!(root, json!(requested.canonicalize()?));
    let segment_options = json!({"root": root, "name": segment});
    let file = run("journal.fs.open", &host, &segment_options, &signal).await?;
    let path = PathBuf::from(file.as_str().ok_or("missing segment path")?);
    assert!(host.take_journal_file(&path).is_some());

    for content in [json!({"old": true}).to_string(), field(&fixture, "value").to_string()] {
        let input = json!({"root": root, "name": target, "windows": cfg!(windows), "content": content});
        run("journal.fs.atomic", &host, &input, &signal).await?;
    }
    let target = requested.join(target.as_str().ok_or("missing cursor name")?);
    assert_eq!(
        json!(tokio::fs::read_to_string(&target).await?),
        *field(expected, "content")
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(
            json!(requested.metadata()?.permissions().mode() & 0o777),
            *field(expected, "rootMode")
        );
        assert_eq!(
            json!(target.metadata()?.permissions().mode() & 0o777),
            *field(expected, "fileMode")
        );
    }
    let occupied = temporary.0.join("not-a-directory");
    tokio::fs::write(&occupied, []).await?;
    let unsafe_name = json!({"root": root, "name": "../outside"});
    let cases = [
        ("journal.fs.open", segment_options, "duplicate"),
        ("journal.fs.root", json!("  "), "blankRoot"),
        ("journal.fs.root", json!(occupied), "occupiedRoot"),
        ("journal.fs.open", unsafe_name.clone(), "unsafeSegment"),
        ("journal.fs.atomic", unsafe_name, "unsafeTarget"),
    ];
    check_failures(&host, &signal, cases, expected).await
}

#[tokio::test(flavor = "current_thread")]
async fn replays_typescript_runtime_delivery_on_the_tokio_filesystem() -> TestResult {
    use ai_agent_sdk::core::io::bridge::sync_policy::Fault;

    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/observability-companions/journal-delivery.json"
    ))?;
    let temporary = Temporary::create()?;
    let options = json!({
        "rootDir": temporary.0, "mode": "audit", "maxSegmentBytes": 67_108_864, "maxRetainedBytes": 1_073_741_824,
        "acknowledgedRetentionMs": 604_800_000, "syncIntervalMs": 100, "syncRecordCount": 256
    });
    let batch = field(&fixture, "batch");
    let event = field(batch, "events").get(0).ok_or("missing recorded event")?;
    let captured = dispatch(
        "journal.runtimeCapture",
        &json!(event.to_string()),
        &mut |kind, payload| match kind {
            "parse" => serde_json::from_str(payload.as_str().unwrap_or_default())
                .map_err(|error| Fault::new("SyntaxError", error.to_string())),
            "isoDate" => Ok(json!(payload == "2026-12-04T03:00:00.000Z")),
            _ => Err(Fault::invalid("unknown journal frame effect")),
        },
    )?;
    let batch_plan = dispatch(
        "journal.runtimeBatch",
        &json!({"batchId": field(batch, "id"), "items": [&captured]}),
        &mut |_, _| Err(Fault::invalid("unexpected batch effect")),
    )?;
    assert_eq!(field(&batch_plan, "acknowledgment"), field(&fixture, "ack"));

    let journal = Journal::new(&options.to_string())?;
    let host = TokioHost::new()?;
    let signal = AbortSignal::default();
    journal.run(("ready", &Value::Null), &host, &signal).await?;
    journal.run(("stage", &captured), &host, &signal).await?;
    let repeated: Value = serde_json::from_str(&journal.policy("claimStage", &captured.to_string())?)?;
    assert_eq!(repeated.pointer("/value/kind"), Some(&json!("done")));
    journal
        .run(("commit", field(&batch_plan, "keys")), &host, &signal)
        .await?;
    journal.run(("close", &Value::Null), &host, &signal).await?;
    let root = temporary.0.join("runtime-delivery");
    let cursor: Value = serde_json::from_str(&tokio::fs::read_to_string(root.join("cursor.json")).await?)?;
    assert_eq!(cursor, *field(&fixture, "cursor"));
    let records = host.call("runtimeJournal.read", json!(root), &signal).await?;
    assert_eq!(records.pointer("/0/item"), Some(event));
    Ok(())
}

async fn check_failures(
    host: &TokioHost,
    signal: &AbortSignal,
    cases: [(&str, Value, &str); 5],
    expected: &Value,
) -> TestResult {
    for (operation, input, key) in cases {
        let error = run(operation, host, &input, signal)
            .await
            .err()
            .ok_or("operation unexpectedly succeeded")?;
        assert_eq!(describe(error), *field(expected, key), "{key}");
    }
    Ok(())
}

fn describe(error: HostError) -> Value {
    let fault = callback_error(error);
    let message = field(&fault, "message");
    if field(&fault, "nodeFault") == "type" {
        return json!({"name": "TypeError", "message": message});
    }
    json!({
        "name": "NodeObservationError", "message": message, "code": "OBSERVABILITY_JOURNAL_IO",
        "causeCode": field(field(&fault, "cause"), "code")
    })
}

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

struct Temporary(PathBuf);

impl Temporary {
    fn create() -> TestResultWith<Self> {
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).map_err(std::io::Error::other)?;
        let path = std::env::temp_dir().join(format!("journal-fs-parity-{:016x}", u64::from_ne_bytes(random)));
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

type TestResultWith<T> = Result<T, Box<dyn Error>>;

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test(flavor = "current_thread")]
async fn replays_typescript_advanced_delivery_on_the_tokio_filesystem() -> TestResult {
    use ai_agent_sdk::core::observability::companion::advanced_journal::{EventIndex, RetainedEvent, acknowledgment};
    use tokio::io::AsyncWriteExt;

    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/observability-companions/journal-advanced.json"
    ))?;
    let temporary = Temporary::create()?;
    let host = TokioHost::new()?;
    let signal = AbortSignal::default();
    let root = run("journal.fs.root", &host, &json!(temporary.0), &signal).await?;
    let event = field(&fixture, "event");
    let id = field(event, "eventId").as_str().ok_or("missing event ID")?;
    let payload = event.to_string();
    let mut no_effect = |_: &str, _: Value| Ok(Value::Null);
    let hash = dispatch("journal.checksum", &json!(payload), &mut no_effect)?;
    let hash = hash.as_str().ok_or("missing checksum")?;
    let mut index = EventIndex::default();
    assert_eq!(index.classify(id, hash), RetainedEvent::New);

    let filename = "2026-12-04-1-parity-recording.jsonl";
    let path = run(
        "journal.fs.open",
        &host,
        &json!({"root": root, "name": filename}),
        &signal,
    )
    .await?;
    let path = PathBuf::from(path.as_str().ok_or("missing segment path")?);
    let mut segment = host.take_journal_file(&path).ok_or("segment handle missing")?;
    let line = dispatch(
        "journal.line",
        &json!({"eventId": id, "payloadJson": payload, "sha256": hash}),
        &mut no_effect,
    )?;
    segment
        .write_all(line.as_str().ok_or("missing journal line")?.as_bytes())
        .await?;
    segment.sync_data().await?;
    index.record(id.to_owned(), hash.to_owned());
    assert_eq!(index.classify(id, hash), RetainedEvent::Duplicate);

    let before = u8::from(!index.is_acknowledged(id));
    index.acknowledge([id.to_owned()]);
    let cursor = index.cursor();
    run(
        "journal.fs.atomic",
        &host,
        &json!({"root": root, "name": "cursor.json", "windows": cfg!(windows), "content": cursor.to_string()}),
        &signal,
    )
    .await?;
    assert_eq!(
        serde_json::from_str::<Value>(&tokio::fs::read_to_string(temporary.0.join("cursor.json")).await?)?,
        cursor
    );

    let payloads = [read_advanced_payload(path).await?];
    let ack = acknowledgment(field(&fixture, "batchId").clone());
    let after = u8::from(!index.is_acknowledged(id));
    let outcome = json!({"ack": ack, "before": before, "count": 1, "after": after, "payloads": payloads});
    assert_eq!(outcome, *field(&fixture, "outcome"));
    Ok(())
}

async fn read_advanced_payload(path: PathBuf) -> TestResultWith<Value> {
    let recovered = tokio::fs::read_to_string(path).await?;
    let envelope: Value = serde_json::from_str(&recovered)?;
    let payload = field(&envelope, "payloadJson").clone();
    let valid = dispatch("journal.envelope", &json!({"envelope": envelope}), &mut |_, _| {
        Ok(Value::Null)
    })?;
    assert_eq!(valid, Value::Bool(true));
    Ok(payload)
}
