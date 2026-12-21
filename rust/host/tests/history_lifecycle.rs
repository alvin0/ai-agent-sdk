use ai_agent_sdk::core::{
    accounting::lifecycle::RunLifecycle,
    agent_policy,
    history::{content, journal::Journal},
    io::bridge::policy::Fault,
};
use serde_json::{Value, json};
use std::{error::Error, io};

type TestResult = Result<(), Box<dyn Error>>;

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

fn array(value: &Value) -> io::Result<&[Value]> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| io::Error::other("recording array missing"))
}

fn sdk_error(error: Fault) -> io::Error {
    io::Error::other(error.message)
}

fn byte_size(value: &Value) -> io::Result<u32> {
    u32::try_from(serde_json::to_vec(value)?.len()).map_err(io::Error::other)
}

#[test]
fn journal_retention_replays_typescript_substitutions_and_restore() -> TestResult {
    let record: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/history/retention.json"))?;
    let (mut journal, mut payloads) = append_recorded_batches(&record)?;
    let plan = journal.stored_image_plan(2);
    assert_eq!(plan, [1, 2]);
    let metrics = agent_policy::dispatch(
        "historyPrune",
        &json!({ "counts": [2], "limit": 2 }),
        &mut |kind, args| {
            if kind != "prune" || args != json!([0, 2]) {
                return Err(Fault::new("Error", "unexpected retention effect"));
            }
            replace_images(&record, &mut payloads).map_err(|error| Fault::new("Error", error.to_string()))
        },
    )
    .map_err(sdk_error)?;
    let pruned = field(&metrics, "imagesPruned")
        .as_u64()
        .ok_or_else(|| io::Error::other("missing pruned count"))?;
    let bytes = field(&metrics, "bytesSaved")
        .as_f64()
        .ok_or_else(|| io::Error::other("missing byte savings"))?;
    journal.remove_images(u32::try_from(pruned)?);
    journal.subtract_bytes(bytes);
    journal.retain_metrics(true, f64::from(u32::try_from(pruned)?), bytes);
    assert_eq!(
        json!({ "version": 1, "entries": payloads }),
        *field(&record, "snapshot")
    );
    let metrics = field(&record, "metrics");
    assert_eq!(
        journal.image_metrics(),
        [
            number(metrics, "imagesRetained"),
            number(metrics, "requestImagesPruned"),
            number(metrics, "requestBytesSaved"),
            number(metrics, "persistedImagesPruned"),
            number(metrics, "persistedBytesSaved"),
        ]
    );
    let rejected = record
        .pointer("/rejected/0/event/message")
        .ok_or_else(|| io::Error::other("no rejection input"))?;
    let error = content::validate_message(rejected, "history entry 4 user.message", &mut |_, _| Ok(()))
        .err()
        .ok_or_else(|| io::Error::other("admitted malformed content"))?;
    assert_eq!(
        json!({ "name": error.name, "message": error.message }),
        *field(&record, "rejection")
    );
    assert_restore(&record, &journal);
    Ok(())
}

fn assert_restore(record: &Value, journal: &Journal) {
    let mut restored = Journal::default();
    restored.commit(&[0, 0, 0], journal.stored_bytes());
    restored.add_images(1, &[0, 1, 1], true);
    assert_eq!(restored.payload_slots(), journal.payload_slots());
    assert_eq!(
        restored.image_metrics(),
        [
            number(field(record, "restoredMetrics"), "imagesRetained"),
            0.0,
            0.0,
            0.0,
            0.0
        ]
    );
}

fn append_recorded_batches(record: &Value) -> Result<(Journal, Vec<Value>), Box<dyn Error>> {
    let mut journal = Journal::default();
    let mut payloads = Vec::new();
    for batch in array(field(record, "writes"))? {
        let mut counts = Vec::new();
        for write in array(batch)? {
            let event = field(write, "event");
            content::validate_message(field(event, "message"), "message", &mut |_, _| Ok(())).map_err(sdk_error)?;
            let seq = u32::try_from(payloads.len())? + 1;
            counts.push(u32::try_from(array(field(field(event, "message"), "content"))?.len())?);
            payloads.push(json!({ "seq": seq, "event": event, "surfaceOp": "append" }));
        }
        let added = u32::try_from(counts.len())?;
        let first = journal.len() + 1;
        let bytes = payloads.iter().try_fold(0.0, |sum, payload| {
            Ok::<_, io::Error>(sum + f64::from(byte_size(payload)?))
        })?;
        journal.commit(&vec![0; counts.len()], bytes);
        journal.add_images(first, &counts, true);
        assert_eq!(journal.len(), first + added - 1);
    }
    Ok((journal, payloads))
}

fn replace_images(record: &Value, entries: &mut [Value]) -> io::Result<Value> {
    let original = entries
        .first_mut()
        .ok_or_else(|| io::Error::other("missing first entry"))?;
    let blocks = original
        .pointer_mut("/event/message/content")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| io::Error::other("missing original image blocks"))?;
    let receipts = array(field(record, "receipts"))?;
    let mut saved = 0;
    for (image, receipt) in blocks.iter_mut().zip(receipts) {
        let size = byte_size(image)?;
        assert_eq!(json!(size), *field(receipt, "serializedBytes"));
        let placeholder = json!({ "type": "text", "text": "[redacted]" });
        saved += size.saturating_sub(byte_size(&placeholder)?);
        *image = placeholder;
    }
    Ok(json!([receipts.len(), saved, saved]))
}

fn number(value: &Value, key: &str) -> f64 {
    field(value, key).as_f64().unwrap_or_default()
}

#[test]
fn ledger_closes_unfinished_operations_in_the_recorded_run() -> TestResult {
    let record: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/accounting/lifecycle.json"))?;
    let mut run = RunLifecycle::default();
    let operations = array(field(&record, "operations"))?;
    let slots: Vec<_> = operations.iter().map(|_| run.record_operation()).collect();
    let closed = *slots
        .first()
        .ok_or_else(|| io::Error::other("missing closed operation"))?;
    let dangling = *slots.get(1).ok_or_else(|| io::Error::other("missing open operation"))?;
    run.end_operation(closed, "success");
    run.close();
    assert!(run.closed());
    assert!(!run.close_open_operation(closed));
    assert!(run.close_open_operation(dangling));
    let projection = field(&record, "projection");
    assert_eq!(json!(run.final_status("success")), *field(projection, "status"));
    let counts = field(projection, "operationCounts");
    assert_eq!(
        run.operation_status(closed),
        Some("success").filter(|key| number(field(counts, "turn"), key) == 1.0)
    );
    assert_eq!(
        run.operation_status(dangling),
        Some("unknown").filter(|key| number(field(counts, "tool"), key) == 1.0)
    );
    Ok(())
}

#[test]
fn batched_history_content_preserves_the_recorded_duplicate_error() -> TestResult {
    let record: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/history/journal.json"))?;
    let writes = array(field(&record, "rejected"))?;
    let rows: Vec<_> = writes
        .iter()
        .map(|write| {
            json!({
                "path": "history entry user.message",
                "value": write.pointer("/event/message"),
                "seen": false,
            })
        })
        .collect();
    let error = agent_policy::dispatch("historyContentBatch", &json!(rows), &mut |_, _| {
        Err(Fault::new(
            "Error",
            "unexpected effect while validating detached content",
        ))
    })
    .err()
    .ok_or_else(|| io::Error::other("admitted duplicate message ID"))?;
    assert_eq!(
        json!({ "name": error.name, "message": error.message }),
        *field(&record, "rejection")
    );
    let compact_rows: Vec<_> = writes
        .iter()
        .enumerate()
        .map(|(index, write)| {
            let message = write.pointer("/event/message").unwrap_or(&Value::Null);
            json!([index + 1, message.get("id"), message.get("role"), false])
        })
        .collect();
    let error = agent_policy::dispatch("historyTextBatch", &json!(compact_rows), &mut |_, _| {
        Err(Fault::new("Error", "unexpected effect while validating detached text"))
    })
    .err()
    .ok_or_else(|| io::Error::other("admitted duplicate text message ID"))?;
    assert_eq!(
        json!({ "name": error.name, "message": error.message }),
        *field(&record, "rejection")
    );
    Ok(())
}
