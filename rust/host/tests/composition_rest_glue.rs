#[path = "embedding/evidence.rs"]
mod evidence;
#[path = "embedding/rejection.rs"]
mod rejection;
use ai_agent_sdk::embedding::{
    BatchResult, Counters, EmbeddingBatch, EmbeddingModel, EmbeddingProvider, ProviderError, Purpose, RetryPolicy,
    Vector,
};
use ai_agent_sdk::{
    TokioHost,
    core::{
        composition::{EmbeddingState, dispatch},
        io::{AbortSignal, HostError, bridge::policy::Fault},
        leaf::assembly::Assembly,
    },
};
use serde_json::{Value, json};
use std::{error::Error, io};

type TestResult = Result<(), Box<dyn Error>>;

fn fault(value: Value) -> io::Error {
    io::Error::other(value.to_string())
}

fn policy(
    operation: &str,
    input: &Value,
    mut effect: impl FnMut(&str, Value) -> Result<Value, Value>,
) -> Result<Value, io::Error> {
    dispatch(operation, input, &mut effect).map_err(fault)
}

#[test]
fn replays_preflight_identities_before_method_capture() -> TestResult {
    let expected: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/preflight-glue.json"
    ))?;
    let metadata = expected.pointer("/generation/providers/0").ok_or("missing provider")?;
    let captured = policy("providerMetadata", &json!(0), |kind, value| {
        Ok(if kind == "defaultModel" {
            field(metadata, "defaultModel")
        } else {
            field(metadata, value.get(1).and_then(Value::as_str).unwrap_or_default())
        })
    })?;
    assert_eq!(&captured, metadata);
    let route = expected.pointer("/generation/defaultProvider").ok_or("missing route")?;
    let scan = policy(
        "providerPreflight",
        &json!({"whole":false, "defaultProvider": route}),
        |kind, _| {
            Ok(match kind {
                "providers" | "apiVersion" => json!(1),
                "kind" => json!("model-provider-plugin"),
                "metadata" => captured.clone(),
                _ => Value::Null,
            })
        },
    )?;
    assert_eq!(scan, json!({"generation":[0],"embedding":[]}));
    let row = expected
        .pointer("/delivery/registrations/0")
        .ok_or("missing exporter")?;
    let registrations = policy("exporterIdentities", &Value::Null, |kind, args| {
        let key = args.get(1).and_then(Value::as_str).unwrap_or_default();
        Ok(match (kind, key) {
            ("registrations", _) | ("exporterField", "apiVersion") => json!(1),
            ("exporterField", "kind") => json!("observation-exporter"),
            ("exporterField", k) => field(&field(row, "exporter"), k),
            ("registrationField", k) => field(row, k),
            _ => Value::Null,
        })
    })?;
    assert_eq!(Some(&registrations), expected.pointer("/delivery/registrations"));
    let mut method_reads = Vec::new();
    policy("exporterMethods", &json!(1), |kind, input| {
        if kind != "checkAbort" && input.get(2) == Some(&Value::Bool(true)) {
            method_reads.push(input.get(1).cloned().unwrap_or_default());
        }
        Ok(Value::Null)
    })?;
    assert_eq!(method_reads, vec![json!("export")]);
    Ok(())
}

fn field(object: &Value, key: &str) -> Value {
    object.get(key).cloned().unwrap_or_default()
}

#[tokio::test(flavor = "current_thread")]
async fn replays_embedding_composition_with_tokio_host() -> TestResult {
    let expected: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/embedding/composition-call.json"
    ))?;
    assert_retry(&expected).await?;
    let model = EmbeddingModel::builder("fixture", "fixture-model")
        .dimensions(2)
        .open(Reverse)?;
    let result = model
        .embed_many(["one", "two", "six"], Purpose::RetrievalDocument)
        .await?;
    let (usage, warnings) = evidence::report(&result);
    let output = json!({"usage":usage,"usageWarnings":warnings});
    assert_usage(&output, &expected);
    let vectors: Vec<Vec<f64>> = serde_json::from_value(field(&field(&expected, "result"), "embeddings"))?;
    assert_eq!(result.vectors, vectors);
    assert_eq!(Some(&json!(result.space)), expected.pointer("/result/space"));
    assert_eq!(output.get("usageWarnings"), expected.pointer("/result/warnings"));
    Ok(())
}

struct Reverse;

impl EmbeddingProvider for Reverse {
    async fn embed_batch(&self, batch: EmbeddingBatch) -> Result<BatchResult, ProviderError> {
        let vectors = batch
            .items
            .iter()
            .rev()
            .map(|item| Vector::new(item.index, vec![f64::from(item.index), 0.5]))
            .collect();
        Ok(BatchResult {
            vectors,
            usage: Some(Counters {
                input_tokens: Some(4),
                total_tokens: Some(4),
            }),
            warnings: Vec::new(),
        })
    }
}

fn assert_usage(output: &Value, expected: &Value) {
    let actual = field(output, "usage");
    let expected = expected.pointer("/result/usage").cloned().unwrap_or_default();
    assert_eq!(actual.get("status"), expected.get("status"));
    for path in [
        "/batches",
        "/batchesWithUsage",
        "/providerAttempts",
        "/inputsFromCache",
        "/inputsFromProvider",
        "/tokens/inputTokens",
        "/tokens/totalTokens",
    ] {
        assert_eq!(
            actual.pointer(path).and_then(Value::as_f64),
            expected.pointer(path).and_then(Value::as_f64)
        );
    }
}

async fn assert_retry(expected: &Value) -> TestResult {
    let policy = RetryPolicy {
        max_retries: Some(0),
        ..RetryPolicy::default()
    };
    let mut failure = ProviderError::new("EMBEDDING_RESPONSE_MALFORMED", "provider vector rejected");
    failure.item_indexes.push(4);
    let retry = rejection::replay_failure(policy, failure.clone())?;
    let original = retry.failure.as_ref() == Some(&failure);
    let result = json!({"phase":retry.phase,"records":retry.records,"error":{"original":original}});
    assert_eq!(retry.delays, Vec::<f64>::new());
    assert_eq!(retry.retryable, Some(false));
    assert_eq!(retry.dispatch.as_deref(), Some("unknown"));
    assert_eq!(result.get("phase"), expected.pointer("/retry/phase"));
    assert_eq!(result.get("records"), expected.pointer("/retry/records"));
    assert_eq!(result.pointer("/error/original"), expected.pointer("/retry/original"));
    Ok(())
}

#[test]
fn replays_embedding_observation_terminal_report() -> TestResult {
    let expected: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/embedding/observation-glue.json"
    ))?;
    let mut state = EmbeddingState::default();
    assert_eq!(
        Some(&state.apply("attempt", Value::Null)),
        expected.get("attemptNumber")
    );
    let reported = expected.get("reported").ok_or("missing provider counters")?;
    let terminal = policy(
        "embeddingObservationEnd",
        &json!({
            "kind":"attempt","start":1,"end":2,
            "terminal":{"status":"success","dispatchState":"sent","complete":true,"reported":reported}
        }),
        |_, _| Ok(Value::Null),
    )?;
    assert_eq!(terminal.get("reported"), Some(reported));
    assert_eq!(terminal.get("coverage"), Some(&json!("complete")));
    let batch = state.apply("allocate", Value::Null);
    assert_eq!(state.apply("end", batch.clone()), json!(true));
    assert_eq!(state.apply("end", batch), json!(false));
    Ok(())
}

#[test]
fn replays_registry_publication_and_cache_invalidation() -> TestResult {
    let expected: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/embedding/registry-glue.json"
    ))?;
    let mut state = EmbeddingState::new(1);
    let mut updates = Vec::new();
    for routes in [json!(["fixture"]), json!(["fixture", "alias"])] {
        let topology = json!([{"id":1, "routes":routes, "models":null}]);
        state.apply("publish", topology);
        updates.push(state.apply("routes", Value::Null));
    }
    assert_eq!(Some(&json!(updates)), expected.get("updates"));
    let options = json!([
        "fixture",
        "fixture-model",
        null,
        null,
        null,
        null,
        null,
        null,
        null,
        null
    ]);
    let lookup = |state: &mut EmbeddingState| {
        serde_json::from_value::<(String, Option<u32>)>(state.apply("find", options.clone()))
    };
    let (key, initial) = lookup(&mut state)?;
    assert_eq!(initial, None);
    let (slot, _): (u32, u32) = serde_json::from_value(state.apply("remember", json!(key)))?;
    let (reused_key, cached) = lookup(&mut state)?;
    assert_eq!(reused_key, key);
    assert_eq!(cached, Some(slot));
    assert_eq!(json!(cached.is_some()), field(&expected, "cached"));
    assert_eq!(Some(&state.apply("size", Value::Null)), expected.get("size"));
    state.apply("clear", Value::Null);
    let (cleared_key, cleared) = lookup(&mut state)?;
    assert_eq!(cleared_key, key);
    assert_eq!(json!(cleared.is_none()), field(&expected, "invalidated"));
    state.apply("publish", json!([]));
    assert_eq!(Some(&state.apply("routes", Value::Null)), expected.get("final"));
    Ok(())
}

#[test]
fn replays_utf16_assembly_and_ignores_closed_delta() -> TestResult {
    let fixture = include_str!("../../../tests/fixtures/parity/stream/assembler-glue.json");
    let fixture = fixture.replace("\\ud800", "\u{e000}\u{e001}");
    let expected: Value = serde_json::from_str(&fixture)?;
    let assembly = Assembly::default();
    assembly.push_text_delta(9, |phase| {
        Ok::<_, Fault>(Some(if phase {
            r#"{"value":"answer"}"#.encode_utf16().collect()
        } else {
            vec![0xd800]
        }))
    })?;
    assembly.push_text_delta(9, |phase| Ok::<_, Fault>((!phase).then(|| vec![0xe9])))?;
    let blocks = assembly.dispatch("blocks", &mut |_, _| Ok(Value::Null))?;
    assert_eq!(blocks.pointer("/0/block"), expected.pointer("/blocks/0"));
    assembly.dispatch("push", &mut |_, field| {
        Ok(match field.as_str() {
            Some("type") => json!("block-end"),
            Some("index") => json!(9),
            Some("blockTypeFromPayload") => json!("text"),
            Some("block") => json!(1),
            _ => Value::Null,
        })
    })?;
    let mut reads = 0;
    assembly.push_text_delta(9, |_| {
        reads += 1;
        Ok::<_, Fault>(None)
    })?;
    assert_eq!(Some(&json!(reads)), expected.get("reads"));
    assert_eq!(
        assembly.dispatch("blocks", &mut |_, _| Ok(Value::Null))?,
        json!([{"ref":1}])
    );
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn replays_memory_and_tool_snapshots_and_logger_policy() -> TestResult {
    use ai_agent_sdk::core::{composition::run_memory, observation};
    let expected: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/memory-logger-snapshot.json"
    ))?;
    for (label, commit) in [("load", false), ("commit", true)] {
        let host = TokioHost::new()?.with_callback("composition", async move |args, _| {
            Ok(match args.get(0).and_then(Value::as_str) {
                Some("begin") => json!(false),
                Some("invoke") if commit => json!({"revision":"r2"}),
                Some("invoke") => json!({"revision":null}),
                Some("succeeded") => json!(true),
                _ => return Err(HostError::Other("Unexpected memory effect".into())),
            })
        });
        let actual = run_memory(
            &host,
            &json!({"commit":commit,"required":true}),
            &AbortSignal::default(),
        )
        .await
        .map_err(fault)?;
        assert_eq!(
            Some(&actual),
            expected.get("memory").and_then(|memory| memory.get(label))
        );
    }
    let snapshots = field(&expected, "snapshots");
    assert_snapshot(&snapshots)?;
    let events = field(&expected, "events");
    for row in events.as_array().into_iter().flatten() {
        let input = field(row, "data");
        let event = observation::dispatch("loggerEvent", &input, &mut |kind, _| {
            Ok(match kind {
                "minimum" => json!("info"),
                "sequence" => field(row, "sequence"),
                _ => Value::Null,
            })
        })?;
        for key in ["priority", "name", "sequence"] {
            assert_eq!(event.get(key), row.get(key));
        }
        for key in ["level", "message"] {
            assert_eq!(event.get("data").and_then(|data| data.get(key)), input.get(key));
        }
    }
    Ok(())
}

fn assert_snapshot(expected: &Value) -> TestResult {
    let tools = field(expected, "tools");
    let row = expected.pointer("/references/0").ok_or("missing tool source")?;
    let revision = field(row, "revision");
    let replay = |names: Value| {
        let mut accepted = Vec::new();
        dispatch(
            "toolSourceSnapshots",
            &json!({"count":1, "names":names}),
            &mut |kind, payload| {
                Ok(match kind {
                    "snapshot" => json!({"revision":revision}),
                    "catalog" => tools.clone(),
                    "catalogBytes" => json!(64),
                    "accept" => {
                        accepted.push(payload);
                        Value::Null
                    }
                    _ => Value::Null,
                })
            },
        )
        .map(|_| accepted)
    };
    assert_eq!(replay(json!([])).map_err(fault)?, vec![revision.clone()]);
    let conflict = replay(tools.clone()).err().ok_or("missing duplicate tool conflict")?;
    assert_eq!(conflict.get("code"), expected.get("conflict"));
    Ok(())
}
