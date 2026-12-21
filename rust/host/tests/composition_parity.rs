use ai_agent_sdk::TokioHost;
use ai_agent_sdk::core::composition::{Queue, dispatch, run_exporters};
use ai_agent_sdk::core::io::AbortSignal;
use serde_json::{Value, json};
use std::{cell::RefCell, error::Error, io, rc::Rc};

fn missing() -> io::Error {
    io::Error::other("Missing composition parity data")
}

fn json_error(error: Value) -> io::Error {
    io::Error::other(error.to_string())
}

#[tokio::test(flavor = "current_thread")]
async fn exporter_lifecycle_matches_the_typescript_recording() -> Result<(), Box<dyn Error>> {
    let recording: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/exporters.json"
    ))?;
    let registrations = recording
        .get("identities")
        .and_then(Value::as_array)
        .ok_or_else(missing)?;
    assert_eq!(Some(&exporter_identities(registrations)?), recording.get("identities"));

    let calls = Rc::new(RefCell::new(Vec::new()));
    let ids: Vec<String> = registrations
        .iter()
        .map(|row| {
            row.pointer("/exporter/id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        })
        .collect();
    let ready_calls = Rc::clone(&calls);
    let ready_ids = ids.clone();
    let close_calls = Rc::clone(&calls);
    let host = TokioHost::new()?
        .with_callback("ready", async move |slot, _| {
            ready_calls
                .borrow_mut()
                .push(format!("ready:{}", id_at(&ready_ids, &slot)));
            Ok(Value::Null)
        })
        .with_callback("shutdown", async move |slot, _| {
            let id = id_at(&ids, &slot);
            close_calls.borrow_mut().push(format!("shutdown:{id}"));
            Ok(if id == "last" { json!("failed") } else { Value::Null })
        });
    let signal = AbortSignal::default();
    run_exporters(&host, "exporterReady", &json!(registrations.len()), &signal)
        .await
        .map_err(json_error)?;
    let owned: Vec<_> = registrations
        .iter()
        .map(|row| row.get("ownership") == Some(&json!("owned")))
        .collect();
    let closed = run_exporters(&host, "exporterClose", &json!(owned), &signal)
        .await
        .map_err(json_error)?;
    assert_eq!(Some(&closed), recording.get("closed"));
    assert_eq!(Some(&json!(*calls.borrow())), recording.get("calls"));
    Ok(())
}

fn exporter_identities(registrations: &[Value]) -> Result<Value, io::Error> {
    dispatch("exporterIdentities", &Value::Null, &mut |kind, input| {
        let row = |index: &Value| {
            index
                .as_u64()
                .and_then(|index| usize::try_from(index).ok())
                .and_then(|index| registrations.get(index))
        };
        let field = input.get(1).and_then(Value::as_str).unwrap_or_default();
        Ok(match kind {
            "registrations" => json!(registrations.len()),
            "exporterField" => match field {
                "kind" => json!("observation-exporter"),
                "apiVersion" => json!(1),
                _ => input
                    .get(0)
                    .and_then(row)
                    .and_then(|row| row.get("exporter"))
                    .and_then(|exporter| exporter.get(field))
                    .cloned()
                    .unwrap_or_default(),
            },
            "registrationField" => input
                .get(0)
                .and_then(row)
                .and_then(|row| row.get(field))
                .cloned()
                .unwrap_or_default(),
            _ => Value::Null,
        })
    })
    .map_err(json_error)
}

fn id_at<'a>(ids: &'a [String], slot: &Value) -> &'a str {
    slot.as_u64()
        .and_then(|slot| usize::try_from(slot).ok())
        .and_then(|slot| ids.get(slot))
        .map(String::as_str)
        .unwrap_or_default()
}

#[test]
fn integration_completeness_matches_the_typescript_recording() -> Result<(), Box<dyn Error>> {
    let recording: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/integration.json"
    ))?;
    for row in recording {
        let input = row.get("input").ok_or_else(missing)?;
        let actual = dispatch("integrationCompleteness", &Value::Null, &mut |kind, _| {
            Ok(match kind {
                "hasExpected" => json!(input.get("expected").is_some()),
                "health" => json!({
                    "integrationEvidence": input.pointer("/health/integrationEvidence"),
                    "source": input.get("source"),
                    "diagnosticEvictions": input.get("diagnosticEvictions"),
                    "cleanup": input.get("cleanup"),
                }),
                "accepted" => input.get("acceptedEventIds").cloned().unwrap_or_default(),
                key => input.get(key).cloned().unwrap_or_default(),
            })
        })
        .map_err(json_error)?;
        assert_eq!(Some(&actual), row.get("result"));
    }
    Ok(())
}

#[test]
fn queue_admission_matches_the_typescript_recording() -> Result<(), Box<dyn Error>> {
    let recording: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/composition/queue.json"))?;
    let limits = dispatch("queueLimits", &Value::Null, &mut |_, field| {
        Ok(field
            .as_str()
            .and_then(|field| recording.get("options")?.get(field))
            .cloned()
            .unwrap_or_default())
    })
    .map_err(json_error)?;
    let mut queue = Queue::new(&limits, true)?;
    let mut evicted = Vec::new();
    let accepted = recording
        .get("accepted")
        .and_then(Value::as_array)
        .ok_or_else(missing)?;
    let inputs = recording.get("inputs").and_then(Value::as_array).ok_or_else(missing)?;
    for (index, (input, expected)) in inputs.iter().zip(accepted).enumerate() {
        let actual = dispatch("queueAdmit", &json!("event"), &mut |kind, payload| match kind {
            "prepare" => {
                let mut input = input.as_object().cloned().unwrap_or_default();
                input.insert(
                    "envelope".into(),
                    recording.get("envelope").cloned().unwrap_or_default(),
                );
                Ok(Value::Object(input))
            }
            "stage" => Ok(Value::Null),
            "eviction" => {
                evicted.push(payload);
                Ok(Value::Null)
            }
            operation => queue
                .apply(operation, &payload)
                .map_err(|error| json!(error.to_string())),
        })
        .map_err(json_error)?;
        assert_eq!(&actual, expected);
        if index == 0 {
            queue.apply("protect", &json!([1]))?;
        }
    }
    assert_eq!(recording.get("retained"), Some(&queue.apply("active", &Value::Null)?));
    assert_eq!(recording.get("evicted"), Some(&json!(evicted)));
    let stats = queue.apply("stats", &Value::Null)?;
    let expected = recording.get("stats").and_then(Value::as_object).ok_or_else(missing)?;
    for (key, value) in expected {
        assert_eq!(value.as_f64(), stats.get(key).and_then(Value::as_f64));
    }
    Ok(())
}

#[test]
fn embedding_cache_matches_the_typescript_recording() -> Result<(), Box<dyn Error>> {
    use ai_agent_sdk::core::embedding::manager::HandleCache;
    use std::collections::HashMap;

    let recording: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/embedding-manager.json"
    ))?;
    let inputs = recording.get("inputs").and_then(Value::as_array).ok_or_else(missing)?;
    let mut lru = HandleCache::new(2);
    let mut cache = HashMap::new();
    let mut handles = Vec::new();
    let mut references = Vec::new();
    for input in inputs {
        let key = dispatch(
            "embeddingHandleKey",
            &json!([
                input.get("provider"),
                input.get("model"),
                input.get("dimensions"),
                null,
                null,
                null,
                null,
                null,
                null,
                null
            ]),
            &mut |_, _| Ok(Value::Null),
        )
        .map_err(json_error)?
        .to_string();
        if let Some(id) = cache.get(&key).copied() {
            lru.touch(id);
            references.push(id - 1);
            continue;
        }
        let id = u32::try_from(handles.len())? + 1;
        handles.push(key.clone());
        let evicted = lru.touch(id);
        if let Some(key) = evicted.checked_sub(1).and_then(|index| handles.get(index as usize)) {
            cache.remove(key);
        }
        cache.insert(key, id);
        references.push(id - 1);
    }
    assert_eq!(recording.get("references"), Some(&json!(references)));
    assert_eq!(recording.get("cached"), Some(&json!(cache.len())));
    Ok(())
}

#[test]
fn provider_preflight_matches_the_typescript_recording() -> Result<(), Box<dyn Error>> {
    let recording: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/providers.json"
    ))?;
    for row in recording {
        replay_provider_plan(&row)?;
    }
    Ok(())
}

fn replay_provider_plan(row: &Value) -> Result<(), Box<dyn Error>> {
    let input = row.get("input").ok_or_else(missing)?;
    let providers = input.get("providers").and_then(Value::as_array).ok_or_else(missing)?;
    let mut config = json!({"whole": true});
    if let Some(default) = input.get("defaultProvider")
        && let Some(config) = config.as_object_mut()
    {
        config.insert("defaultProvider".into(), default.clone());
    }
    let plan = dispatch("providerPreflight", &config, &mut |kind, argument| {
        if kind == "providers" {
            return Ok(json!(providers.len()));
        }
        let source = argument
            .as_u64()
            .and_then(|index| usize::try_from(index).ok())
            .and_then(|index| providers.get(index));
        if kind == "metadata" {
            return provider_metadata(source);
        }
        Ok(source.and_then(|source| source.get(kind)).cloned().unwrap_or_default())
    });
    match plan {
        Ok(indexes) => replay_provider_selection(row, &indexes, providers, config.get("defaultProvider"))?,
        Err(error) => {
            let expected = row.get("error").ok_or_else(missing)?;
            for key in ["failureCode", "stage", "reason", "conflict"] {
                assert_eq!(error.get(key), expected.get(key));
            }
            assert_eq!(
                error.get("aggregate").cloned().unwrap_or(json!([])),
                expected.get("aggregate").ok_or_else(missing)?.clone()
            );
        }
    }
    Ok(())
}

fn provider_metadata(source: Option<&Value>) -> Result<Value, Value> {
    dispatch("providerMetadata", &Value::Null, &mut |kind, argument| {
        let key = if kind == "defaultModel" {
            "defaultModel"
        } else {
            argument.get(1).and_then(Value::as_str).unwrap_or_default()
        };
        Ok(source.and_then(|source| source.get(key)).cloned().unwrap_or_default())
    })
}

fn replay_provider_selection(
    row: &Value,
    indexes: &Value,
    sources: &[Value],
    default: Option<&Value>,
) -> Result<(), Box<dyn Error>> {
    let capture = |kind: &str| {
        indexes
            .get(kind)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|index| {
                let source = index
                    .as_u64()
                    .and_then(|index| usize::try_from(index).ok())
                    .and_then(|index| sources.get(index));
                provider_metadata(source).map_err(json_error)
            })
            .collect::<Result<Vec<_>, _>>()
    };
    let providers = capture("generation")?;
    let embedding = capture("embedding")?;
    assert_eq!(row.pointer("/plan/generation/providers"), Some(&json!(providers)));
    assert_eq!(row.pointer("/plan/embedding/providers"), Some(&json!(embedding)));
    let topology = dispatch("providerTopology", &json!(providers), &mut |_, _| Ok(Value::Null)).map_err(json_error)?;
    assert_eq!(row.get("topology"), Some(&topology));
    for model in row.get("models").and_then(Value::as_array).into_iter().flatten() {
        let mut input = serde_json::Map::new();
        input.insert("providers".into(), json!(providers));
        if let Some(default) = default {
            input.insert("defaultProvider".into(), default.clone());
        }
        if let Some(target) = model.get("target") {
            input.insert("target".into(), target.clone());
        }
        let actual = dispatch("resolveModelTarget", &Value::Object(input), &mut |_, value| {
            Ok(json!(value.to_string()))
        });
        match actual {
            Ok(target) => assert_eq!(model.get("value"), Some(&target)),
            Err(error) => assert_eq!(model.get("error"), Some(&error)),
        }
    }
    Ok(())
}

#[derive(serde::Deserialize)]
struct BatchPrefixInput {
    start: usize,
    empty: f64,
    bytes: f64,
    count: usize,
    sizes: Vec<f64>,
}

#[derive(serde::Deserialize)]
struct BatchPrefixRow {
    input: BatchPrefixInput,
    selected: Option<Vec<usize>>,
    error: Option<String>,
}

#[test]
fn batch_prefixes_match_the_typescript_recording() -> Result<(), Box<dyn Error>> {
    let recording: Vec<BatchPrefixRow> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/batch-prefix.json"
    ))?;
    for BatchPrefixRow { input, selected, error } in recording {
        let end = input.start.saturating_add(input.count).min(input.sizes.len());
        let sizes = input.sizes.get(input.start..end).ok_or_else(missing)?;
        let count = ai_agent_sdk::core::delivery::delivery_batch_prefix(sizes, input.empty, input.bytes);
        if let Ok(count) = usize::try_from(count) {
            let ordinals: Vec<_> = (input.start + 1..=input.start + count).collect();
            assert_eq!(selected, Some(ordinals));
        } else {
            assert_eq!(error.as_deref(), Some("Queue admitted an undeliverable item"));
        }
    }
    Ok(())
}
