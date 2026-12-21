use ai_agent_sdk::{
    TokioHost,
    core::{
        accounting::UsageCounters,
        io::{AbortSignal, HostError, bridge::sync_policy::Fault},
        observability,
        observation::dispatch,
        trace_index::TraceIndex,
    },
};
use serde_json::{Value, json};
use std::error::Error;

type TestResult = Result<(), Box<dyn Error>>;

fn fixtures() -> serde_json::Result<Value> {
    serde_json::from_str(include_str!("../../../tests/fixtures/parity/observation/core.json"))
}

fn delivery() -> serde_json::Result<Value> {
    serde_json::from_str(include_str!("../../../tests/fixtures/parity/observation/delivery.json"))
}

fn rows<'a>(value: &'a Value, field: &str) -> impl Iterator<Item = &'a Value> {
    value.get(field).and_then(Value::as_array).into_iter().flatten()
}

fn field<'a>(value: &'a Value, name: &str) -> &'a Value {
    value.get(name).unwrap_or(&Value::Null)
}

fn no_effects(kind: &str, _: Value) -> Result<Value, Fault> {
    Err(Fault::invalid(format!("unexpected parity effect {kind}")))
}

#[derive(Default)]
struct JsonHost(Vec<Option<Value>>);

impl JsonHost {
    fn keep(&mut self, value: Option<Value>) -> Value {
        let handle = self.0.len();
        self.0.push(value);
        json!(handle)
    }

    fn load(&self, handle: &Value) -> Option<&Value> {
        let index = usize::try_from(handle.as_u64()?).ok()?;
        self.0.get(index)?.as_ref()
    }

    fn effect(&mut self, kind: &str, input: Value) -> Result<Value, Fault> {
        Ok(match kind {
            "read" => {
                let parent = input.get(0).and_then(|handle| self.load(handle));
                let key = input.get(1);
                let child = match (parent, key) {
                    (Some(parent), Some(Value::String(key))) => parent.get(key),
                    (Some(parent), Some(key)) => key
                        .as_u64()
                        .and_then(|i| usize::try_from(i).ok())
                        .and_then(|i| parent.get(i)),
                    _ => None,
                };
                self.keep(child.cloned())
            }
            "field" | "fieldMetadata" | "readDescribe" => {
                let handle = self.effect("read", input)?;
                let child = self.load(&handle);
                match kind {
                    "field" => describe(child),
                    "fieldMetadata" => metadata(child),
                    _ => json!([handle, describe(child)]),
                }
            }
            "fields" => Value::Array(
                input
                    .get(1)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(|key| self.effect("field", json!([input.get(0), key])))
                    .collect::<Result<Vec<_>, _>>()?,
            ),
            "describe" => describe(self.load(&input)),
            "keys" => json!(
                self.load(&input)
                    .and_then(Value::as_object)
                    .map(|map| map.keys().collect::<Vec<_>>())
            ),
            "length" => json!(self.load(&input).and_then(Value::as_array).map(Vec::len)),
            "redact" => input.get(1).cloned().unwrap_or_default(),
            "isoDate" => json!(input == "2026-01-01T00:00:00.000Z"),
            "toString" => json!(self.load(&input).and_then(Value::as_str)),
            "serializedSize" => json!(input.to_string().len()),
            _ => return no_effects(kind, input),
        })
    }
}

fn describe(value: Option<&Value>) -> Value {
    match value {
        Some(value @ Value::String(_)) => json!(["string", value]),
        Some(value @ Value::Number(_)) => json!(["number", value]),
        Some(value @ Value::Bool(_)) => json!(["boolean", value]),
        Some(Value::Array(_)) => json!(["array"]),
        Some(Value::Object(_)) => json!(["object"]),
        Some(Value::Null) => json!(["null", null]),
        None => json!(["undefined"]),
    }
}

fn metadata(value: Option<&Value>) -> Value {
    match value {
        Some(Value::String(text)) => json!(["string", text.encode_utf16().count()]),
        Some(Value::Array(values)) => json!(["array", values.len()]),
        _ => describe(value),
    }
}

#[test]
fn replays_typescript_event_privacy_and_projections() -> TestResult {
    for row in rows(&fixtures()?, "events") {
        let mut json_host = JsonHost::default();
        let source = json_host.keep(row.get("input").cloned());
        let event = dispatch(
            "sanitizeEvent",
            &json!({ "source": source, "content": row.pointer("/options/content") }),
            &mut |kind, value| json_host.effect(kind, value),
        )?;
        assert_eq!(&event, field(row, "expected"));
        assert_eq!(json!(event.to_string().len()), *field(row, "bytes"));
        for (projection, expected) in [
            (observability::trace(&event), "trace"),
            (observability::log(&event), "log"),
            (observability::metrics(&event), "metrics"),
        ] {
            assert_eq!(&projection, field(row, expected));
        }
    }
    Ok(())
}

#[test]
fn replays_typescript_receipts_and_errors() -> TestResult {
    let fixtures = fixtures()?;
    for row in rows(&fixtures, "receipts") {
        let outcome = dispatch(
            "receipt",
            &json!({ "receipt": row.get("input"), "eventId": row.get("eventId") }),
            &mut no_effects,
        );
        if let Some(expected) = row.get("error") {
            assert_eq!(outcome.err().map(|error| json!(error.message)).as_ref(), Some(expected));
        } else {
            assert_eq!(&outcome?, field(row, "expected"));
        }
    }
    for row in rows(&fixtures, "errors") {
        let input = field(row, "input");
        let facts = if input.get("message").is_some() {
            json!({ "kind": "record", "name": input.get("type"), "message": input.get("message"),
                "code": input.get("code"), "retryable": input.get("retryable"), "status": input.get("status") })
        } else if input.is_object() {
            json!({ "kind": "object", "message": "[object Object]" })
        } else {
            json!({ "kind": "number", "message": input.to_string() })
        };
        assert_eq!(&dispatch("safeError", &facts, &mut no_effects)?, field(row, "expected"));
    }
    Ok(())
}

#[test]
fn replays_typescript_usage_validation() -> TestResult {
    let fixtures = fixtures()?;
    for row in rows(&fixtures, "usage") {
        let input = field(row, "input");
        let get = |key| input.get(key).and_then(Value::as_f64);
        let validation = UsageCounters {
            input_tokens: get("inputTokens"),
            output_tokens: get("outputTokens"),
            total_tokens: get("totalTokens"),
            reasoning_tokens: get("reasoningTokens"),
            ..UsageCounters::default()
        }
        .validate(true);
        let expected = field(row, "expected");
        assert_eq!(validation.complete, field(expected, "complete") == true);
        assert_eq!(validation.overflow, field(expected, "overflow") == true);
        let reported = field(expected, "reported");
        for (key, counter) in [
            ("inputTokens", validation.counters.input_tokens),
            ("outputTokens", validation.counters.output_tokens),
            ("totalTokens", validation.counters.total_tokens),
            ("reasoningTokens", validation.counters.reasoning_tokens),
        ] {
            assert_eq!(counter, reported.get(key).and_then(Value::as_f64));
        }
        let invalid = validation.invalid_fields | validation.invalid_relationships;
        assert_eq!(
            u64::from(invalid.count_ones()),
            expected
                .get("invalidFields")
                .and_then(Value::as_array)
                .map_or(0, |fields| fields.len() as u64)
        );
    }
    Ok(())
}

#[test]
fn replays_typescript_usage_coverage() -> TestResult {
    let fixtures = fixtures()?;
    for row in rows(&fixtures, "coverage") {
        let attempts = field(row, "input").as_array().ok_or("missing attempts")?;
        let coverage = dispatch("usageCoverage", &json!(attempts.len()), &mut |kind, index| {
            let attempt = index
                .as_u64()
                .and_then(|index| usize::try_from(index).ok())
                .and_then(|index| attempts.get(index));
            Ok(match kind {
                "dispatch" => json!(attempt.and_then(|attempt| attempt.get("dispatchState"))),
                "coverage" => json!(attempt.and_then(|attempt| attempt.get("coverage"))),
                "usage" => json!(
                    attempt
                        .and_then(|attempt| attempt.get("reported"))
                        .and_then(Value::as_object)
                        .is_some_and(|reported| !reported.is_empty())
                ),
                "estimate" => json!(false),
                _ => return no_effects(kind, index),
            })
        })?;
        assert_eq!(&coverage, field(row, "expected"));
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn replays_typescript_trace_index_and_export_acknowledgments() -> TestResult {
    let fixtures = delivery()?;
    let mut index = TraceIndex::default();
    for row in rows(&fixtures, "index") {
        let input = field(row, "input");
        let id: Vec<_> = input
            .get(1)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .encode_utf16()
            .collect();
        let result = if input.get(0).and_then(Value::as_str) == Some("open") {
            let parent: Vec<_> = input
                .get(2)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .encode_utf16()
                .collect();
            index.open(&id, Some(&parent))?
        } else {
            index.latest(&id)
        };
        assert_eq!(json!(result), *field(row, "expected"));
    }
    let batch = field(&fixtures, "batch");
    let memory = field(&fixtures, "memory").clone();
    assert_eq!(
        dispatch(
            "exportAck",
            &json!({ "batchId": batch.get("batchId"), "retryable": false }),
            &mut no_effects
        )?,
        memory
    );
    let signal = AbortSignal::default();
    let host = TokioHost::new()?.with_callback("export", async move |_, _| Ok(memory.clone()));
    assert_eq!(observability::export(&host, batch.clone(), &signal).await?, true);
    for row in rows(&fixtures, "exports") {
        let ack = row.get("ack").cloned();
        let failure = row.get("error").cloned();
        let host = TokioHost::new()?.with_callback("export", async move |_, _| {
            ack.clone()
                .ok_or_else(|| HostError::Callback(failure.clone().unwrap_or_default()))
        });
        let result = observability::export(&host, batch.clone(), &signal).await;
        if let Some(error) = row.get("error") {
            assert_eq!(result, Err(HostError::Callback(error.clone())));
        } else {
            assert_eq!(result?, false);
        }
    }
    Ok(())
}
