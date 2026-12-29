use ai_agent_sdk::core::{
    io::bridge::policy::Fault,
    leaf::{self, assembly::Assembly, observation_queue::ObservationQueue},
};
use serde_json::{Value, json};
use std::error::Error;

#[path = "core_leaf/continuation.rs"]
mod continuation;
#[path = "core_leaf/host.rs"]
mod host;
#[path = "core_leaf/observation.rs"]
mod observation;
#[path = "core_leaf/timing.rs"]
mod timing;
use host::{Arena, field, items, text};

type TestResult = Result<(), Box<dyn Error>>;

fn no_effect(kind: &str, _: Value) -> Result<Value, Fault> {
    Err(Fault::new("Error", format!("Unexpected effect {kind}")))
}

fn equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| equal(a, b)),
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, value)| b.get(key).is_some_and(|other| equal(value, other)))
        }
        _ => left == right,
    }
}

fn assert_parity(actual: &Value, expected: &Value) {
    assert!(equal(actual, expected), "actual {actual} expected {expected}");
}

fn check(row: &Value, actual: Result<Value, Fault>) -> TestResult {
    if let Some(expected) = row.get("error") {
        let error = actual.err().ok_or("expected the recorded error")?;
        assert_eq!(&serde_json::to_value(error)?, expected, "{row}");
    } else {
        assert_parity(&actual?, field(row, "value"));
    }
    Ok(())
}

#[test]
fn primitive_leaf_recordings() -> TestResult {
    let rows: Vec<Value> = serde_json::from_str(include_str!("../../../tests/fixtures/parity/primitives/leaf.json"))?;
    for row in rows {
        let operation = text(field(&row, "operation"));
        let input = field(&row, "input");
        let result = match operation {
            "drainBackoff" => Ok(timing::backoff(input)?),
            "utf8Bytes" => Ok(replay_utf8(input)?),
            // Descriptor walks over live JS values are TypeScript-owned.
            "detach" | "isJsonValue" | "jsonSnapshot" => continue,
            _ => Err(Fault::new("Error", format!("Unknown primitive recording {operation}"))),
        };
        check(&row, result)?;
    }
    Ok(())
}

fn replay_utf8(input: &Value) -> Result<Value, Box<dyn Error>> {
    let words: Vec<u16> = serde_json::from_value(input.clone())?;
    let mut encoded = String::from("\"");
    for word in words {
        use std::fmt::Write as _;
        write!(encoded, "\\u{word:04x}")?;
    }
    encoded.push('"');
    let reply: Value = serde_json::from_str(&leaf::binding("utf8Bytes", &encoded, |_, _| Ok(String::new()))?)?;
    Ok(field(&reply, "value").clone())
}

#[test]
fn error_and_message_recordings() -> TestResult {
    let errors: Vec<Value> = serde_json::from_str(include_str!("../../../tests/fixtures/parity/errors/leaf.json"))?;
    for row in errors {
        let op = text(field(&row, "operation"));
        let input = field(&row, "input");
        let mut arena = Arena::default();
        let result = match op {
            "modelError" => leaf::dispatch(op, input, &mut |_, key| {
                Ok(input
                    .get(text(&key))
                    .map_or_else(|| json!({}), |value| json!({ "value": value })))
            }),
            "contextOverflow" | "quotaExceeded" => leaf::dispatch(op, input, &mut no_effect),
            _ => {
                let handle = arena.put(input.clone());
                leaf::dispatch(op, &handle, &mut |kind, payload| arena.error_effect(kind, &payload))
            }
        };
        check(&row, result)?;
    }
    let messages: Vec<Value> = serde_json::from_str(include_str!("../../../tests/fixtures/parity/message/leaf.json"))?;
    for row in messages {
        let op = text(field(&row, "operation"));
        let mut arena = Arena::default();
        let input = arena.put(field(&row, "input").clone());
        let result = leaf::dispatch(op, &input, &mut |kind, payload| arena.message_effect(kind, &payload));
        check(
            &row,
            result.map(|result| {
                if op.starts_with("project") {
                    arena.take(&result).clone()
                } else {
                    result
                }
            }),
        )?;
    }
    Ok(())
}

#[test]
fn platform_recordings() -> TestResult {
    let rows: Vec<Value> = serde_json::from_str(include_str!("../../../tests/fixtures/parity/platform/leaf.json"))?;
    for row in rows {
        let input = field(&row, "input");
        if text(field(&row, "operation")) == "timeout" {
            check(&row, leaf::dispatch("timeout", input, &mut no_effect))?;
            continue;
        }
        let mut ids = items(field(input, "ids")).iter();
        let mut ticks = items(field(input, "ticks")).iter();
        let mut logs = Vec::new();
        let mut terminal = false;
        let mut effect = |kind: &str, payload: Value| {
            Ok(match kind {
                "randomId" => ids.next().cloned().unwrap_or_default(),
                "clock" => ticks.next().cloned().unwrap_or_default(),
                "markTerminal" => {
                    terminal = true;
                    Value::Null
                }
                "ownError" => input.get(text(&payload)).cloned().unwrap_or_default(),
                "log" => {
                    logs.push(payload);
                    Value::Null
                }
                _ => return no_effect(kind, payload),
            })
        };
        let state = leaf::dispatch("capabilityStart", input, &mut effect)?;
        leaf::dispatch(
            "capabilityEnd",
            &json!({
                "state": state, "status": input.get("status"), "terminal": false,
            }),
            &mut effect,
        )?;
        assert!(terminal);
        assert_parity(&json!(logs), field(&row, "value"));
    }
    Ok(())
}

#[test]
fn assembly_recording() -> TestResult {
    let rows: Vec<Value> = serde_json::from_str(include_str!("../../../tests/fixtures/parity/stream/leaf.json"))?;
    for row in rows {
        if field(&row, "operation") == "idleTimer" {
            check(&row, Ok(timing::idle(field(&row, "input"))?))?;
            continue;
        }
        let mut arena = Arena::default();
        let assembler = Assembly::default();
        for chunk in items(field(&row, "input")) {
            assembler.dispatch("push", &mut |kind, payload| arena.stream_effect(kind, &payload, chunk))?;
        }
        let mut apply = |operation| {
            assembler.dispatch(operation, &mut |kind, payload| {
                arena.stream_effect(kind, &payload, &Value::Null)
            })
        };
        let blocks = apply("blocks")?;
        let interrupted = apply("interruptedBlocks")?;
        let replay = apply("replay")?;
        let finish = apply("finish")?;
        let has_calls = apply("hasToolCalls")?;
        let text_blocks = apply("textBlocks")?;
        let envelope = arena.take(field(&replay, "ref"));
        let kept = items(field(&replay, "kept"));
        let entries = items(field(envelope, "blocks"));
        let entries: Vec<_> = kept
            .iter()
            .filter_map(|n| {
                n.as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .and_then(|n| entries.get(n))
            })
            .collect();
        let text_blocks: Vec<_> = items(&text_blocks)
            .iter()
            .map(|entry| {
                json!({
                    "index": arena.take(field(entry, "index")),
                    "block": arena.block(field(entry, "block")),
                    "beforeNativeCall": field(entry, "beforeNativeCall"),
                })
            })
            .collect();
        let actual = json!({
            "blocks": items(&blocks).iter().map(|block| arena.block(block)).collect::<Vec<_>>(),
            "interrupted": items(&interrupted).iter().map(|block| arena.block(block)).collect::<Vec<_>>(),
            "replay": { "response": field(envelope, "response"), "blocks": entries },
            "finish": arena.take(&finish),
            "hasToolCalls": has_calls,
            "textBlocks": text_blocks,
        });
        check(&row, Ok(actual))?;
    }
    Ok(())
}

#[test]
fn queue_recording() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/observation/queue.json"))?;
    let limits = field(&fixture, "limits");
    let limit = |key| field(limits, key).as_f64().unwrap_or_default();
    let mut queue = ObservationQueue::new(
        limit("maxQueueEvents"),
        limit("maxQueueBytes"),
        limit("maxBatchEvents"),
        limit("maxBatchBytes"),
    )?;
    for definition in items(field(&fixture, "definitions")) {
        queue.dispatch(
            "add",
            &json!({
                "eventId": field(definition, "id"), "priority": field(definition, "priority"),
                "bytes": field(definition, "bytes"), "pending": field(definition, "pending"),
                "sequence": 1, "runId": "recording",
            }),
        )?;
    }
    let ids = queue.dispatch("ids", &Value::Null)?;
    let result = json!({
        "bytes": queue.dispatch("bytes", &Value::Null)?,
        "ids": ids,
        "latest": queue.dispatch("get", &json!("dup"))?,
        "evict": queue.dispatch("admission", &json!(30))?,
        "step": queue.dispatch("stepIds", &json!([1, ["one", "two"]]))?,
        "batch": queue.dispatch("batch", &json!([ids, "one"]))?,
        "settled": queue.dispatch("settle", &json!([0, "one"]))?,
        "backlog": queue.dispatch("backlog", &json!("one"))?,
        "deleted": queue.dispatch("delete", &json!(2))?,
        "latestAfterDelete": queue.dispatch("get", &json!("dup"))?,
    });
    assert_parity(&result, field(&fixture, "value"));
    Ok(())
}

#[test]
fn embedding_result_recordings() -> TestResult {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/embedding/validation.json"))?;
    let batch = field(&fixture, "batch");
    for case in items(field(&fixture, "cases")) {
        let result = validate_fixture(batch, items(field(case, "vectors")))?;
        let expected = field(case, "error");
        if expected.is_null() {
            assert!(result.is_null());
        } else {
            for key in ["message", "code"] {
                assert_eq!(field(&result, key), field(expected, key));
            }
            for key in ["limit", "itemIndexes"] {
                assert_eq!(field(field(&result, "facts"), key), field(expected, key));
            }
        }
    }
    Ok(())
}

fn validate_fixture(batch: &Value, rows: &[Value]) -> Result<Value, Box<dyn Error>> {
    use ai_agent_sdk::core::embedding::engine::{self, EmbeddingError, Truncation, VectorFacts};
    let mut facts = Vec::new();
    for vector in rows {
        let index = serde_json::from_value(field(vector, "index").clone())?;
        let values = items(field(vector, "values"))
            .iter()
            .map(|n| n.as_f64().unwrap_or(f64::NAN))
            .collect::<Vec<_>>();
        facts.push(VectorFacts::read(index, &values, field(vector, "truncated") == true));
    }
    let expected = items(field(batch, "items"))
        .iter()
        .map(|item| field(item, "index").as_f64().unwrap_or(f64::NAN))
        .collect::<Vec<_>>();
    let actual = facts.iter().map(|row| row.index).collect::<Vec<_>>();
    let truncation = if field(batch, "truncation") == "reject" {
        Truncation::Reject
    } else {
        Truncation::Allow
    };
    let result = engine::indexes(&expected, &actual)
        .and_then(|()| engine::vectors(&facts, field(batch, "dimensions").as_f64(), truncation));
    let Err(error) = result else { return Ok(Value::Null) };
    let EmbeddingError::InvalidVector(issue) = error else {
        return Err(error.into());
    };
    let indexes = (!issue.item_indexes.is_empty()).then_some(issue.item_indexes);
    let limit = issue.limit.map(|value| value.to_string().parse::<u32>()).transpose()?;
    Ok(json!({"code":issue.code,"message":issue.message,"facts":{"itemIndexes":indexes,"limit":limit}}))
}
