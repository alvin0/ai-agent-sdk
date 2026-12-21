use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortController, HostError, bridge::sync_policy::Fault},
        observability, observation,
    },
};
use serde_json::{Value, json};
use std::{cell::Cell, rc::Rc};

use super::{
    TestResult,
    host::{field, items, text},
};

#[test]
fn observation_leaf_recordings() -> TestResult {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("../../../../tests/fixtures/parity/observation/leaf.json"))?;
    for case in cases {
        let input = field(&case, "input");
        let input_type = if input.is_string() { "string" } else { "object" };
        let actual = if field(&case, "operation") == "spanSnapshot" {
            observation::dispatch("spanSnapshot", &Value::Null, &mut |kind, key| {
                Ok(match kind {
                    "hasCorrelation" => json!(field(input, "correlation").is_object()),
                    "field" => field(field(input, "correlation"), text(&key)).clone(),
                    "traceparent" => field(input, "traceparent").clone(),
                    "hasEnd" => json!(field(input, "endMissing") != &Value::Bool(true)),
                    _ => return Err(Fault::invalid(kind)),
                })
            })?
        } else {
            observation::dispatch("safeErrorFromHost", &json!({ "source": 0 }), &mut |kind, key| {
                Ok(match kind {
                    "isError" => json!(false),
                    "type" => json!(input_type),
                    "string" => input.clone(),
                    "own" => field(input, text(key.get(1).unwrap_or(&Value::Null))).clone(),
                    "code" => field(input, "code").clone(),
                    "diagnosticCode" => field(field(input, "cause"), "code").clone(),
                    _ => return Err(Fault::invalid(kind)),
                })
            })?
        };
        assert_eq!(actual, *field(&case, "value"));
    }
    Ok(())
}

#[test]
fn observation_bus_options_recordings() -> TestResult {
    let cases: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/parity/observation/bus-options.json"
    ))?;
    for case in cases {
        let input = field(&case, "input");
        let result = observation::dispatch("busOptions", &Value::Null, &mut |name, key| {
            Ok(match name {
                "limit" => {
                    let limit = field(input, text(&key));
                    json!([limit, limit.is_null()])
                }
                "content" => input.get(name).cloned().unwrap_or_else(|| json!("none")),
                "minimumLogLevel" => input.get(name).cloned().unwrap_or_else(|| json!("info")),
                "includeErrorStacks" => json!(false),
                "redactors" => Value::Null,
                _ => return Err(Fault::invalid(name)),
            })
        });
        if let Some(expected) = case.get("error") {
            let fault = result.err().ok_or("expected a bus options error")?;
            let actual = serde_json::to_value(fault)?;
            assert_eq!(field(&actual, "type"), field(expected, "name"));
            assert_eq!(field(&actual, "message"), field(expected, "message"));
        } else {
            let mut expected = field(&case, "value").clone();
            expected
                .as_object_mut()
                .ok_or("expected an options object")?
                .remove("redactors");
            assert_eq!(result?, expected);
        }
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn flush_replays_exporter_acknowledgments_through_tokio() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/parity/observation/delivery.json"
    ))?;
    let good = field(&fixture, "memory").clone();
    let failing = items(field(&fixture, "exports"));
    for (scenario, success) in std::iter::once((&good, true)).chain(failing.iter().map(|case| (case, false))) {
        let batch = field(field(&fixture, "batch"), "batchId").clone();
        let scenario = scenario.clone();
        let attempted = Rc::new(Cell::new(false));
        let progressed = Rc::new(Cell::new(false));
        let failed = Rc::new(Cell::new(false));
        let host = fixture_host(batch, scenario, &attempted, (&progressed, &failed))?;
        let outcome =
            observability::flush(&host, &json!({ "registrations": 1 }), &AbortController::new().signal()).await?;
        assert_eq!(field(&outcome, "progressed"), &json!(success));
        assert_eq!(progressed.get(), success);
        assert_eq!(failed.get(), !success);
    }
    Ok(())
}

fn fixture_host(
    batch: Value,
    scenario: Value,
    attempted: &Rc<Cell<bool>>,
    counts: (&Rc<Cell<bool>>, &Rc<Cell<bool>>),
) -> Result<TokioHost, HostError> {
    let (progressed, failed) = counts;
    let attempted = Rc::clone(attempted);
    let select = move |_, _| {
        let attempted = attempted.replace(true);
        async move { Ok(json!(!attempted)) }
    };
    let progressed = Rc::clone(progressed);
    let acknowledge = move |_, _| {
        progressed.set(true);
        async { Ok(Value::Null) }
    };
    let failed = Rc::clone(failed);
    let record = move |_, _| {
        failed.set(true);
        async { Ok(Value::Null) }
    };
    Ok(TokioHost::new()?
        .with_callback("selectExporter", |_, _| async { Ok(json!("parity")) })
        .with_callback("selectBatch", select)
        .with_callback("yield", |_, _| async { Ok(json!(false)) })
        .with_callback("abortState", |_, _| async { Ok(Value::Null) })
        .with_callback("createBatch", move |_, _| {
            let batch = batch.clone();
            async move { Ok(batch) }
        })
        .with_callback("export", move |_, _| {
            let scenario = scenario.clone();
            async move {
                if let Some(error) = scenario.get("error") {
                    return Err(HostError::Callback(error.clone()));
                }
                Ok(scenario.get("ack").cloned().unwrap_or(scenario))
            }
        })
        .with_callback("bestEffort", |_, _| async { Ok(json!(true)) })
        .with_callback("recordFailure", record)
        .with_callback("settleFailed", |_, _| async { Ok(Value::Null) })
        .with_callback("acknowledge", acknowledge)
        .with_callback("endFlush", |_, _| async { Ok(json!(false)) }))
}

#[tokio::test(flavor = "current_thread")]
async fn durable_bus_checkpoint_replays_through_tokio() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/parity/observation/bus-checkpoint.json"
    ))?;
    let event = field(&fixture, "event");
    let event_id = text(field(event, "eventId"));
    let expected = field(&fixture, "outcome");
    let calls = Rc::new(std::cell::RefCell::new(Vec::new()));
    let host = checkpoint_host(event, &calls)?;
    let signal = AbortController::new().signal();
    ai_agent_sdk::core::io::Host::call(&host, "stage", event.clone(), &signal).await?;
    let flush = observability::flush(&host, &json!({"registrations": 1}), &signal).await?;
    let boundary = (field(&flush, "progressed") == &json!(true)).then_some("local-durable");
    let checkpoint = observability::checkpoint_receipt(event_id, boundary);
    let shutdown = observability::shutdown(&host, &json!(1), &signal).await?;
    assert_eq!(
        json!({"checkpoint": checkpoint, "shutdown": shutdown, "calls": *calls.borrow()}),
        *expected
    );
    Ok(())
}

fn checkpoint_host(event: &Value, calls: &Rc<std::cell::RefCell<Vec<Value>>>) -> Result<TokioHost, HostError> {
    let batch = json!("checkpoint");
    let host = fixture_host(
        batch.clone(),
        json!({"batchId": batch, "accepted": true}),
        &Rc::default(),
        (&Rc::default(), &Rc::default()),
    )?;
    let id = field(event, "eventId").clone();
    let export = Rc::clone(calls);
    let stage = Rc::clone(calls);
    let shutdown = Rc::clone(calls);
    let host = host
        .with_callback("stage", move |event, _| {
            stage.borrow_mut().push(json!(["stage", field(&event, "eventId")]));
            std::future::ready(Ok(Value::Null))
        })
        .with_callback("export", move |_, _| {
            export.borrow_mut().push(json!(["export", id]));
            std::future::ready(Ok(json!({"batchId": batch, "accepted": true})))
        })
        .with_callback("flush", |_, _| async {
            Ok(json!({"complete": true, "exportedEvents": 0, "pendingEvents": 0,
                "rejectedCritical": 0, "timedOut": false}))
        })
        .with_callback("selectShutdown", |_, _| async { Ok(json!(true)) })
        .with_callback("shutdownExporter", move |_, _| {
            shutdown.borrow_mut().push(json!(["shutdown"]));
            std::future::ready(Ok(Value::Null))
        });
    Ok(host)
}
