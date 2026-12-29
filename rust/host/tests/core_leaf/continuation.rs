use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortController, HostError, bridge::policy::Fault},
        leaf::{self, assembly::Assembly, stream},
        observability, observation,
    },
};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc};

use super::{
    TestResult, assert_parity,
    host::{field, items, text},
};

#[test]
fn embedding_profile_usage() -> TestResult {
    let rows: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/parity/embedding/profile-usage.json"
    ))?;
    for row in rows {
        let operation = text(field(&row, "operation"));
        let input = field(&row, "input");
        let output = match operation {
            "unknownEmbeddingModel" => unknown_model(input)?,
            "embeddingProfile" => {
                let captured = profile_facts(input);
                let output = leaf::dispatch(operation, &captured, &mut unused)?;
                let lazy = leaf::dispatch(operation, &Value::Null, &mut |kind, value| {
                    embedding_effect(input, kind, &value)
                })?;
                assert_parity(&lazy, field(&row, "value"));
                output
            }
            "embeddingUsage" => {
                let counters = [field(input, "inputTokens"), field(input, "totalTokens")];
                let fields = counters.map(counter_fact);
                leaf::dispatch(operation, &json!(fields), &mut unused)?
            }
            _ => leaf::dispatch(operation, input, &mut |kind, value| {
                embedding_effect(input, kind, &value)
            })?,
        };
        assert_parity(&output, field(&row, "value"));
    }
    Ok(())
}

// A replay row contains the host's original model and request. The bulk binding passes
// only the captured fields. The callback-based leaf reads them with a null packet.
fn profile_facts(input: &Value) -> Value {
    let model = field(input, "model");
    let mut facts = field(input, "options").as_object().cloned().unwrap_or_default();
    for key in ["provider", "id", "modelRevision"] {
        if let Some(value) = model.get(key) {
            facts.insert(key.to_owned(), value.clone());
        }
    }
    for key in ["compatibilityIdentity", "representation", "defaultDimensions"] {
        let capability = field(model, key);
        if field(capability, "state") == "supported" {
            facts.insert(key.to_owned(), field(capability, "value").clone());
        }
    }
    Value::Object(facts)
}

fn counter_fact(value: &Value) -> Value {
    if value.is_number() || value.is_null() {
        value.clone()
    } else {
        json!("NaN")
    }
}

fn unknown_model(input: &Value) -> Result<Value, Fault> {
    let names = leaf::dispatch("embeddingUnknownCapabilities", &Value::Null, &mut unused)?;
    let model = input.get(1);
    let mut fields = serde_json::Map::from_iter([
        ("provider".into(), json!(input.get(0))),
        ("id".into(), json!(model)),
        ("name".into(), json!(model)),
    ]);
    for name in items(&names) {
        fields.insert(text(name).into(), json!({ "state": "unknown" }));
    }
    Ok(Value::Object(fields))
}

fn embedding_effect(input: &Value, kind: &str, key: &Value) -> Result<Value, Fault> {
    let name = text(key);
    let model = field(input, "model");
    let options = field(input, "options");
    Ok(match kind {
        "model" if name == "modelRevision" => json!(model.get(name).is_some()),
        "model" if name == "modelRevisionValue" => field(model, "modelRevision").clone(),
        "model" => field(model, name).clone(),
        "request" | "override" => field(options, name).clone(),
        "capture" => Value::Null,
        "supported" => json!(field(field(model, name), "state") == "supported"),
        "declared" => field(field(model, name), "value").clone(),
        "postProcessing" | "field" => space_effect(kind, input, key),
        _ => return unused(kind, key.clone()),
    })
}

fn space_effect(kind: &str, input: &Value, key: &Value) -> Value {
    let side = if kind == "field" { key.get(0) } else { Some(key) };
    let index = side
        .and_then(Value::as_u64)
        .and_then(|id| usize::try_from(id).ok())
        .unwrap_or_default();
    let profile = input.get(index).unwrap_or(input);
    if kind == "postProcessing" {
        return json!(profile.get("postProcessing").is_some());
    }
    let name = key.get(1).map_or("", text);
    let value = if matches!(name, "kind" | "revision") {
        field(field(profile, "postProcessing"), name)
    } else {
        field(profile, name)
    };
    if name == "dimensions" {
        json!([value.to_string(), false])
    } else {
        json!([value, true])
    }
}

fn unused(kind: &str, _: Value) -> Result<Value, Fault> {
    Err(Fault::new("Error", format!("Unexpected effect {kind}")))
}

fn observation_rows() -> serde_json::Result<Vec<Value>> {
    serde_json::from_str(include_str!(
        "../../../../tests/fixtures/parity/observation/projections-shutdown.json"
    ))
}

#[test]
fn projections_and_logger() -> TestResult {
    for row in observation_rows()? {
        let input = field(&row, "input");
        let output = match text(field(&row, "operation")) {
            "projectTrace" => observability::trace(input),
            "projectLog" => observability::log(input),
            "projectMetrics" => observability::metrics(input),
            "logger" => logger(input)?,
            _ => continue,
        };
        assert_parity(&output, field(&row, "value"));
    }
    Ok(())
}

fn logger(input: &Value) -> TestResultWithValue {
    let mut event = observation::dispatch(
        "loggerEvent",
        &json!({ "level": "warn", "message": "warning" }),
        &mut |effect, _| match effect {
            "minimum" => Ok(json!("info")),
            "id" | "timestamp" => Ok(json!("fixture")),
            "monotonic" => Ok(json!(12)),
            "sequence" => Ok(json!(4)),
            _ => Err(ai_agent_sdk::core::io::bridge::sync_policy::Fault::invalid(effect)),
        },
    )?;
    let object = event.as_object_mut().ok_or("expected logger event")?;
    object.remove("eventId");
    object.remove("occurredAt");
    object.insert("resource".into(), field(input, "resource").clone());
    object.insert("correlation".into(), field(input, "correlation").clone());
    object
        .get_mut("data")
        .and_then(Value::as_object_mut)
        .ok_or("expected logger fields")?
        .insert("fields".into(), json!({ "outer": true, "child": true, "detail": 1 }));
    Ok(json!([event]))
}

type TestResultWithValue = Result<Value, Box<dyn std::error::Error>>;

#[tokio::test(flavor = "current_thread")]
async fn shutdown_replays_through_tokio() -> TestResult {
    let row = observation_rows()?
        .into_iter()
        .find(|row| field(row, "operation") == "shutdown")
        .ok_or("missing shutdown recording")?;
    let input = field(&row, "input");
    let expected = field(&row, "value");
    let calls = Rc::new(RefCell::new(Vec::new()));
    let exporters = items(field(input, "exporters")).to_vec();
    let failure = field(input, "failure").clone();
    let mut completed = field(expected, "flush").clone();
    completed
        .as_object_mut()
        .ok_or("invalid flush result")?
        .insert("complete".into(), json!(true));
    let host = TokioHost::new()?
        .with_callback("flush", move |_, _| std::future::ready(Ok(completed.clone())))
        .with_callback("selectShutdown", {
            let calls = Rc::clone(&calls);
            move |position: Value, _| {
                let id = position
                    .as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .and_then(|n| exporters.get(n));
                calls.borrow_mut().push(id.cloned().unwrap_or_default());
                std::future::ready(Ok(json!(true)))
            }
        })
        .with_callback("shutdownExporter", {
            let calls = Rc::clone(&calls);
            move |_, _| std::future::ready(shutdown_result(calls.borrow().last() == Some(&failure)))
        })
        .with_callback("recordShutdownFailure", |_, _| async { Ok(Value::Null) });
    let count = items(field(input, "exporters")).len();
    let report = observability::shutdown(&host, &json!(count), &AbortController::new().signal()).await?;
    assert_parity(&json!({ "calls": *calls.borrow(), "flush": report }), expected);
    Ok(())
}

fn shutdown_result(fails: bool) -> Result<Value, HostError> {
    if fails {
        Err(HostError::Callback(json!("failed")))
    } else {
        Ok(Value::Null)
    }
}

#[test]
fn accumulated_text_recording() -> TestResult {
    let rows: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/parity/stream/continuation.json"
    ))?;
    let row = rows
        .iter()
        .find(|row| field(row, "operation") == "textAccumulator")
        .ok_or("missing text recording")?;
    let input = field(row, "input");
    let assembler = Assembly::default();
    let apply = |op, data: &Value| -> TestResultWithValue {
        let raw = assembler.binding(op, &data.to_string(), |_, _| Err("unexpected host call".into()))?;
        let result: Value = serde_json::from_str(&raw)?;
        Ok(field(&result, "value").clone())
    };
    apply("appendText", field(input, "initial"))?;
    let mut trace = Vec::new();
    for part in items(field(input, "parts")) {
        apply("appendText", part)?;
        trace.push(json!([
            apply("text", &Value::Null)?,
            apply("textLength", &Value::Null)?
        ]));
    }
    assert_parity(&json!(trace), field(row, "value"));
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn watchdog_recordings() -> TestResult {
    let rows: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/parity/stream/continuation.json"
    ))?;
    for row in rows.iter().filter(|row| field(row, "operation") == "streamWatchdog") {
        let mode = text(field(row, "input"));
        let (completed, stalled) = (mode == "completed", mode == "teardown");
        let signal = AbortController::new().signal();
        let attempts = Rc::new(RefCell::new(json!({ "reads": 0, "closes": 0 })));
        let host = watchdog_host(completed, stalled, &attempts)?;
        let (chunks, error) = watchdog_outcome(&host, &signal).await?;
        let counts = attempts.borrow();
        assert_parity(
            &json!({
                "reads": field(&counts, "reads"), "closes": field(&counts, "closes"),
                "chunks": chunks, "error": error,
            }),
            field(row, "value"),
        );
    }
    Ok(())
}

fn increment(counts: &RefCell<Value>, key: &str) -> u64 {
    let mut counts = counts.borrow_mut();
    let next = field(&counts, key).as_u64().unwrap_or_default() + 1;
    if let Some(counts) = counts.as_object_mut() {
        counts.insert(key.into(), json!(next));
    }
    next
}

fn watchdog_host(completed: bool, stalled: bool, attempts: &Rc<RefCell<Value>>) -> Result<TokioHost, HostError> {
    let reads = Rc::clone(attempts);
    let closes = Rc::clone(attempts);
    Ok(TokioHost::new()?
        .with_callback("next", move |_, _| {
            let reads = increment(&reads, "reads");
            async move { watchdog_read(completed, reads).await }
        })
        .with_callback("close", move |_, _| {
            increment(&closes, "closes");
            async move {
                if stalled {
                    std::future::pending().await
                } else {
                    Ok(Value::Null)
                }
            }
        })
        .with_callback("timeout", |_, _| async { Err(HostError::Callback(json!("idle"))) }))
}

async fn watchdog_read(completed: bool, reads: u64) -> Result<Value, HostError> {
    if !completed {
        return std::future::pending().await;
    }
    Ok(if reads == 1 { json!("chunk") } else { Value::Null })
}

async fn watchdog_outcome(
    host: &TokioHost,
    signal: &ai_agent_sdk::core::io::AbortSignal,
) -> Result<(Vec<Value>, Value), HostError> {
    let mut chunks = Vec::new();
    let time = json!(5);
    loop {
        match stream::watch(host, "streamPull", &time, signal).await {
            Ok(Value::Null) => return Ok((chunks, Value::Null)),
            Ok(chunk) => chunks.push(chunk),
            Err(HostError::Callback(error)) => {
                let teardown = stream::watch(host, "streamTeardown", &time, signal).await;
                let failure = if teardown.is_ok() {
                    error
                } else {
                    json!("stream source ignored cancellation for more than 5ms")
                };
                return Ok((chunks, failure));
            }
            Err(error) => return Err(error),
        }
    }
}

#[test]
fn platform_resource_ownership() -> TestResult {
    use ai_agent_sdk::core::lifecycle::RuntimeLeaseState;

    let expected: Value = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/parity/platform/resources.json"
    ))?;
    let mut owner = RuntimeLeaseState::default();
    let mut disposed = RuntimeLeaseState::default();
    let initial = json!([!owner.is_open(), 1, 1, false]);
    assert!(disposed.complete_if_open());
    assert!(!disposed.complete_if_open());
    let after_dispose = json!([!owner.is_open(), 0, 0, false]);
    let mut active = RuntimeLeaseState::default();
    assert!(owner.complete_if_open());
    let active_aborted = active.complete_if_open();
    assert!(!owner.complete_if_open());
    let after_close = json!([!owner.is_open(), 0, 0, false]);
    assert_parity(
        &json!({
            "snapshots": [initial, after_dispose, after_close],
            "activeAborted": active_aborted,
        }),
        &expected,
    );
    Ok(())
}
