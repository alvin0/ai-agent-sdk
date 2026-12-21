use ai_agent_sdk::core::{io::bridge::sync_policy::Fault, observability::companion::dispatch};
use serde_json::{Value, json};
use std::error::Error;

type TestResult = Result<(), Box<dyn Error>>;

const RECORDING: &str =
    include_str!("../../../tests/fixtures/parity/observability-companions/journal-runtime-frame.json");

#[test]
fn replays_typescript_runtime_journal_frames_and_receipts() -> TestResult {
    let fixture: Value = serde_json::from_str(RECORDING)?;
    let mut items = Vec::new();
    for frame in array(&fixture, "frames")? {
        let expected_capture = field(frame, "captured");
        let expected_read = field(frame, "read");
        let capture = dispatch(
            "journal.runtimeCapture",
            field(expected_capture, "payloadJson"),
            &mut frame_effect,
        )?;
        assert_eq!(capture, *expected_capture);
        let input = json!({
            "line": field(&capture, "line"), "segment": field(expected_read, "segment"),
            "lineNumber": field(expected_read, "line"),
        });
        assert_eq!(
            dispatch("journal.runtimeRead", &input, &mut frame_effect)?,
            *expected_read
        );
        items.push(capture);
    }
    let batch = field(&fixture, "batch");
    let receipt = dispatch(
        "journal.runtimeBatch",
        &json!({"batchId": field(batch, "id"), "items": items}),
        &mut frame_effect,
    )?;
    assert_eq!(receipt, *field(&fixture, "receipt"));
    check_frame_errors(&fixture, batch)
}

fn check_frame_errors(fixture: &Value, batch: &Value) -> TestResult {
    let mut record = array(batch, "runRecords")?
        .first()
        .cloned()
        .ok_or("missing run record")?;
    record
        .as_object_mut()
        .ok_or("invalid recorded run record")?
        .insert("runId".into(), json!(["invalid"]));
    let fault = dispatch("journal.runtimeCapture", &json!(record.to_string()), &mut frame_effect)
        .err()
        .ok_or("invalid item accepted")?;
    assert_eq!(
        json!(fault.message),
        *field(field(fixture, "captureFailure"), "message")
    );
    let fault = dispatch("journal.runtimeRead", &json!({"line": "{}"}), &mut frame_effect)
        .err()
        .ok_or("invalid frame accepted")?;
    assert_eq!(json!(fault.message), *field(field(fixture, "parseFailure"), "message"));
    Ok(())
}

#[test]
fn replays_typescript_journal_options() -> TestResult {
    let fixture: Value = serde_json::from_str(RECORDING)?;
    let fixture = field(&fixture, "options");
    let actual = options(field(fixture, "input"))?;
    assert_eq!(actual, *field(fixture, "expected"));
    for row in array(fixture, "failures")? {
        let input = row.get(0).ok_or("missing options")?;
        let expected = row.get(1).ok_or("missing fault")?;
        let fault = options(input).err().ok_or("invalid options accepted")?;
        let actual = serde_json::to_value(fault)?;
        assert_eq!(field(&actual, "type"), field(expected, "name"));
        assert_eq!(field(&actual, "message"), field(expected, "message"));
    }
    Ok(())
}

fn frame_effect(kind: &str, payload: Value) -> Result<Value, Fault> {
    match kind {
        "parse" => serde_json::from_str(payload.as_str().unwrap_or_default())
            .map_err(|error| Fault::new("SyntaxError", error.to_string())),
        "isoDate" => Ok(json!(payload == "2026-12-04T03:00:00.000Z")),
        _ => Err(Fault::invalid("unknown fixture effect")),
    }
}

fn options(input: &Value) -> Result<Value, Fault> {
    dispatch("journal.runtimeOptions", &Value::Null, &mut |effect, name| {
        let value = name.as_str().and_then(|name| input.get(name));
        match effect {
            "isOptions" => Ok(json!(input.is_object())),
            "field" | "limit" => Ok(value.cloned().unwrap_or_default()),
            "validCallback" => Ok(json!(value.is_none())),
            "captureCallback" => Ok(Value::Null),
            _ => Err(Fault::invalid("unknown fixture effect")),
        }
    })
}

fn field<'a>(value: &'a Value, name: &str) -> &'a Value {
    value.get(name).unwrap_or(&Value::Null)
}

fn array<'a>(value: &'a Value, name: &str) -> Result<&'a [Value], Box<dyn Error>> {
    value
        .get(name)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| format!("invalid {name}").into())
}
