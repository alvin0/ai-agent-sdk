use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortController, AbortSignal, Host, HostError},
        testkit::embedding_case::{self, Check},
    },
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{cell::RefCell, error::Error, rc::Rc};

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
enum Variant {
    Success,
    TaskError,
    CloseError,
    StartupError,
    BadSetup,
    BadCleanup,
}

#[derive(Deserialize)]
struct Recording {
    variant: Variant,
    trace: Vec<Value>,
    result: Value,
}

#[derive(Default)]
struct State {
    trace: Vec<Value>,
    setup: usize,
    cleanup: usize,
}

#[tokio::test]
async fn embedding_case_closes_as_recorded_by_typescript() -> Result<(), Box<dyn Error>> {
    let rows: Vec<Recording> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/testkit/embedding-lifecycle.json"
    ))?;
    for row in rows {
        let state = Rc::new(RefCell::new(State::default()));
        let capture = Rc::clone(&state);
        let variant = row.variant;
        let host = TokioHost::new()?.with_callback("testkit.embedding", async move |effect, _| {
            execute(&mut capture.borrow_mut(), variant, &effect)
        });
        let result = run_case(&host, &AbortController::new().signal()).await;
        let output = match result {
            Ok(()) => json!({ "value": null }),
            Err(HostError::Callback(error)) => json!({ "error": error }),
            Err(error) => return Err(error.into()),
        };
        assert_eq!(output, row.result);
        assert_eq!(state.borrow().trace, row.trace);
    }
    Ok(())
}

fn execute(state: &mut State, variant: Variant, effect: &Value) -> Result<Value, HostError> {
    match effect.as_str() {
        Some("start") => {
            state.trace.push(json!(["start", 37, 41]));
            if variant == Variant::StartupError {
                return Err(fail("Error", "startup failed"));
            }
            state.setup = usize::from(variant != Variant::BadSetup);
        }
        Some("snapshot") => {
            state.trace.push(json!(["snapshot", state.setup, state.cleanup]));
            return Ok(json!({ "setup": state.setup, "cleanup": state.cleanup }));
        }
        Some("task") => {
            state.trace.push(json!(["task"]));
            if matches!(variant, Variant::TaskError | Variant::CloseError) {
                return Err(fail("Error", "task failed"));
            }
        }
        Some("close") => {
            state.trace.push(json!(["close"]));
            if variant == Variant::CloseError {
                return Err(fail("Error", "close failed"));
            }
            state.cleanup = usize::from(variant != Variant::BadCleanup);
        }
        _ => return Err(HostError::Other("unknown embedding case effect".into())),
    }
    Ok(Value::Null)
}

async fn run_case(host: &TokioHost, signal: &AbortSignal) -> Result<(), HostError> {
    let call = async |name| host.call("testkit.embedding", json!(name), signal).await;
    let runtime = call("start").await?;
    let snapshot = call("snapshot").await?;
    Check::Setup
        .verify(snapshot.get("setup") == Some(&json!(1)))
        .map_err(|error| fail("ConformanceAssertionError", &error.message))?;
    embedding_case::run_and_close(
        &runtime,
        async |_| call("task").await.map(|_| ()),
        async |_| call("close").await.map(|_| ()),
    )
    .await?;
    let snapshot = call("snapshot").await?;
    Check::Cleanup
        .verify(snapshot.get("cleanup") == Some(&json!(1)))
        .map_err(|error| fail("ConformanceAssertionError", &error.message))
}

fn fail(name: &str, message: &str) -> HostError {
    HostError::Callback(json!({ "name": name, "message": message }))
}

#[test]
fn recorded_embedding_case_admission_matches_shared_checks() -> Result<(), Box<dyn Error>> {
    let rows: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/testkit/embedding-case.json"
    ))?;
    for row in rows {
        let expected = row.get("result").ok_or("missing TypeScript recording")?;
        let actual = match case_admission(&row) {
            Ok(value) => json!({ "value": value }),
            Err(error) => json!({ "error": { "name": "ConformanceAssertionError", "message": error.message } }),
        };
        assert_eq!(&actual, expected);
    }
    Ok(())
}

fn case_admission(row: &Value) -> Result<Value, ai_agent_sdk::core::io::bridge::sync_policy::Fault> {
    let value = row.get("value").unwrap_or(&Value::Null);
    let variant = row.get("variant").and_then(Value::as_str);
    match row.get("operation").and_then(Value::as_str) {
        Some("create") => {
            Check::Object.verify(variant != Some("null"))?;
            Check::Identity.verify(variant != Some("identity"))?;
            Check::Route.verify(variant != Some("route"))?;
            Check::Model.verify(variant != Some("model"))?;
            Check::Inert.verify(!matches!(variant, Some("setup" | "cleanup" | "dispatch")))?;
            Ok(json!({
                "provider": row.pointer("/input/route"), "model": "fixture-embedding",
                "dimensions": 4, "concurrency": 2, "batchLimits": {"maxItems": 2, "maxTokens": 128, "maxBytes": 1024},
            }))
        }
        Some("limits") => {
            Check::Limits.verify(
                ["maxItems", "maxTokens", "maxBytes"]
                    .iter()
                    .all(|key| value.get(key).is_some()),
            )?;
            let items = value.get("maxItems").and_then(Value::as_f64).unwrap_or(f64::NAN);
            let count = row.get("inputCount").and_then(Value::as_f64).unwrap_or(f64::NAN);
            embedding_case::batch_limit(items, count, &items.to_string(), &count.to_string())?;
            Ok(value.clone())
        }
        Some("concurrency") => {
            embedding_case::concurrency(value.as_f64())?;
            Ok(value.clone())
        }
        Some("space") => {
            Check::Space.verify(value.as_str().is_some_and(|space| !space.is_empty()))?;
            Ok(value.clone())
        }
        _ => Err(ai_agent_sdk::core::io::bridge::sync_policy::Fault::invalid(
            "Unknown embedding case recording",
        )),
    }
}
