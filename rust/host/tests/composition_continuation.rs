use ai_agent_sdk::TokioHost;
use ai_agent_sdk::core::composition::{close_runtime, dispatch, run_memory, start_runtime};
use ai_agent_sdk::core::embedding::manager::Topology;
use ai_agent_sdk::core::io::AbortSignal;
use serde_json::{Value, json};
use std::{cell::RefCell, error::Error, io, rc::Rc};

fn fault(error: Value) -> io::Error {
    io::Error::other(error.to_string())
}

fn step(input: &Value) -> &str {
    input.get(0).and_then(Value::as_str).unwrap_or_default()
}

#[tokio::test(flavor = "current_thread")]
async fn startup_and_close_match_the_typescript_recording() -> Result<(), Box<dyn Error>> {
    let recording: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/continuation.json"
    ))?;
    let calls = Rc::new(RefCell::new(Vec::new()));
    let components = Rc::new(RefCell::new(Vec::new()));
    let trace = Rc::clone(&calls);
    let closed = Rc::clone(&components);
    let host = TokioHost::new()?.with_callback("composition", async move |input, _| {
        Ok(match step(&input) {
            "activate" => {
                trace.borrow_mut().extend(["setup:one", "setup:two"]);
                Value::Null
            }
            "startupAdmission" => json!([false, 0, 1_000]),
            "quiescence" => json!("settled"),
            "closingComponents" => json!({"providers": 2}),
            "closeClock" => json!([0, 1_000]),
            "closeProvider" => {
                let id = input.get(1).and_then(Value::as_u64).unwrap_or_default();
                trace.borrow_mut().push(close_label(id));
                closed.borrow_mut().push(json!({
                    "kind": "provider-registration", "id": format!("provider-{id}"), "status": "closed"
                }));
                Value::Null
            }
            _ => Value::Null,
        })
    });
    let signal = AbortSignal::default();
    start_runtime(&host, &signal).await.map_err(fault)?;
    let result = close_runtime(&host, &signal).await.map_err(fault)?;
    assert_eq!(
        Some(&json!({"calls": *calls.borrow(), "components": *components.borrow(), "quiescenceEnd": result})),
        recording.get("lifecycle")
    );
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn memory_store_matches_the_typescript_recording() -> Result<(), Box<dyn Error>> {
    let recording: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/memory-store.json"
    ))?;
    let calls = Rc::new(RefCell::new(Vec::new()));
    let signal = AbortSignal::default();
    for (commit, label, response) in [
        (false, "load:fixture-key", json!({"revision": null})),
        (true, "commit:fixture-key", json!({"failed": true})),
    ] {
        let trace = Rc::clone(&calls);
        let host = TokioHost::new()?.with_callback("composition", async move |input, _| {
            Ok(memory_callback(step(&input), &trace, label, &response))
        });
        let mut result = run_memory(&host, &json!({"commit": commit}), &signal)
            .await
            .map_err(fault)?;
        if let Some(error) = result.get_mut("error").and_then(Value::as_object_mut) {
            error.retain(|key, _| key == "code");
            error.insert("name".into(), json!("AgentSdkError"));
        }
        assert_eq!(Some(&result), recording.get(if commit { "commit" } else { "load" }));
    }
    assert_eq!(Some(&json!(*calls.borrow())), recording.get("calls"));
    Ok(())
}

fn close_label(id: u64) -> &'static str {
    if id == 0 { "close:one" } else { "close:two" }
}

fn memory_callback(step: &str, trace: &RefCell<Vec<&'static str>>, label: &'static str, response: &Value) -> Value {
    match step {
        "invoke" => {
            trace.borrow_mut().push(label);
            response.clone()
        }
        "succeeded" => json!(true),
        _ => Value::Null,
    }
}

#[test]
fn quiescence_summary_matches_the_typescript_recording() -> Result<(), Box<dyn Error>> {
    let expected: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/quiescence.json"
    ))?;
    let inputs = json!({"reason":"settled", "entries":[["embedding-call",true,true],["agent-run",true,true]]});
    let report = dispatch("runtimeQuiescence", &inputs, &mut |_, _| Ok(Value::Null)).map_err(fault)?;
    assert_eq!(report, expected);
    Ok(())
}

#[test]
fn embedding_topology_matches_the_typescript_recording() -> Result<(), Box<dyn Error>> {
    let expected: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/embedding-topology.json"
    ))?;
    let mut topology = json!([]);
    register(&mut topology, 1, "shared", &Value::Null)?;
    let models = json!(["scoped"]);
    register(&mut topology, 2, "shared", &models)?;
    let before = paths(&topology)?;
    let index = dispatch("embeddingRouteIndex", &topology, &mut |_, _| Ok(Value::Null)).map_err(fault)?;
    let words: Vec<u32> = index
        .get("words")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_u64)
        .filter_map(|word| u32::try_from(word).ok())
        .collect();
    let winner = Topology::new(&words).resolve(1, 1);
    register(&mut topology, 2, "alternate", &models)?;
    let after = paths(&topology)?;
    dispatch("embeddingDispose", &json!(1), &mut |kind, payload| match kind {
        "topology" => Ok(topology.clone()),
        _ => {
            topology = payload;
            Ok(Value::Null)
        }
    })
    .map_err(fault)?;
    let error = dispatch(
        "embeddingRegistration",
        &json!({"id":1, "replace":true}),
        &mut |_, _| Ok(json!(true)),
    )
    .err();
    let actual = json!({
        "before":before, "wins":winner == 2, "after":after,
        "failure":error.as_ref().and_then(|error| error.get("code")), "final":paths(&topology)?
    });
    assert_eq!(actual, expected);
    Ok(())
}

fn register(topology: &mut Value, id: u64, route: &str, models: &Value) -> Result<(), io::Error> {
    let mut routes = [json!({"value":route})].into_iter();
    dispatch(
        "embeddingRegistration",
        &json!({"id":id, "models":models}),
        &mut |kind, payload| {
            Ok(match kind {
                "topology" => topology.clone(),
                "commit" => {
                    *topology = payload;
                    Value::Null
                }
                "nextRoute" => routes.next().unwrap_or_default(),
                "providerId" => json!(route),
                "providerNameLength" => json!(route.len()),
                _ => json!(true),
            })
        },
    )
    .map_err(fault)?;
    Ok(())
}

fn paths(topology: &Value) -> Result<Value, io::Error> {
    dispatch("embeddingRoutes", topology, &mut |_, _| Ok(Value::Null)).map_err(fault)
}

#[test]
fn tool_source_matches_the_typescript_recording() -> Result<(), Box<dyn Error>> {
    let expected: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/tool-source.json"
    ))?;
    let duplicate = dispatch("toolSources", &Value::Null, &mut |kind, _| {
        Ok(if kind == "sources" { json!(2) } else { json!("source") })
    });
    let unsupported = dispatch("toolSourceDefinition", &json!(true), &mut |kind, _| {
        Ok(if kind == "kind" { json!("tool-source") } else { json!(2) })
    });
    let mut revision = Value::Null;
    dispatch(
        "toolSourceSnapshots",
        &json!({"count":1, "names":[]}),
        &mut |kind, input| {
            Ok(match kind {
                "snapshot" => json!({"revision":"r1"}),
                "catalog" => json!([]),
                "catalogBytes" => json!(0),
                _ => {
                    revision = input;
                    Value::Null
                }
            })
        },
    )
    .map_err(fault)?;
    assert_eq!(
        duplicate.err().as_ref().and_then(|error| error.get("conflict")),
        expected.pointer("/errors/0/conflict")
    );
    assert_eq!(
        unsupported.err().as_ref().and_then(|error| error.get("code")),
        expected.pointer("/errors/1/code")
    );
    assert_eq!(Some(&revision), expected.pointer("/snapshot/references/0/revision"));
    Ok(())
}

#[test]
fn provider_activation_failure_matches_the_typescript_recording() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/activation.json"
    ))?;
    let failure = fixture
        .get("failed")
        .ok_or_else(|| io::Error::other("Missing activation fixture"))?;
    let input = json!({"action":"activationFailure","input":{
        "id":"provider-1","code":"CAPABILITY_STARTUP_FAILED","aborted":false,"count":1
    }});
    let plan = dispatch("providerActivation", &input, &mut |_, _| Ok(Value::Null)).map_err(fault)?;
    let order = plan.get("order").and_then(Value::as_array).ok_or("missing rollback")?;
    assert_eq!(order, &vec![json!(0)]);
    let mut result = plan.get("failure").cloned().ok_or("missing failure")?;
    let mut cleanup = vec![failure.pointer("/cleanup/0").ok_or("missing partial cleanup")?];
    for index in order {
        let row = index.as_u64().ok_or("missing index")? + 1;
        cleanup.push(failure.pointer(&format!("/cleanup/{row}")).ok_or("missing cleanup")?);
    }
    result
        .as_object_mut()
        .ok_or("not a failure")?
        .insert("cleanup".into(), json!(cleanup));
    for key in ["component", "failureCode", "reason", "stage", "cleanup"] {
        assert_eq!(result.get(key), failure.get(key));
    }
    Ok(())
}

#[test]
fn observation_terminal_delivery_matches_the_typescript_recording() -> Result<(), Box<dyn Error>> {
    let rows: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/final-delivery.json"
    ))?;
    for row in rows {
        let input = row.get("input").unwrap_or(&Value::Null);
        let result = dispatch("terminalDelivery", input, &mut |_, _| Ok(Value::Null));
        match result {
            Ok(value) => assert_eq!(row.get("result"), Some(&value)),
            Err(error) => assert_eq!(row.get("error"), error.get("name")),
        }
    }
    Ok(())
}

#[test]
fn diagnostic_retention_matches_the_typescript_recording() -> Result<(), Box<dyn Error>> {
    use ai_agent_sdk::core::delivery::DiagnosticRingBudget;
    use serde::Deserialize;

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Recording {
        max_events: f64,
        max_bytes: f64,
        sizes: Vec<f64>,
        steps: Vec<Step>,
    }

    #[derive(Deserialize)]
    struct Step {
        evicted: i32,
        counters: [f64; 3],
    }

    let rows: Vec<Recording> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/diagnostic-budget.json"
    ))?;
    for row in rows {
        let mut budget = DiagnosticRingBudget::new(row.max_events, row.max_bytes)?;
        for (size, step) in row.sizes.into_iter().zip(row.steps) {
            assert_eq!(budget.record(size)?, step.evicted);
            assert_eq!(budget.counters(), step.counters);
        }
    }
    Ok(())
}
