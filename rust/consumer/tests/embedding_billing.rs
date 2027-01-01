//! Physical sends, cache keys, warnings and usage agree across both hosts.
use ai_agent_sdk::embedding::{
    BatchResult, CacheEntry, CacheFuture, Counters, Coverage, EmbeddingBatch, EmbeddingCache, EmbeddingMany,
    EmbeddingModel, EmbeddingProvider, Limits, ProviderError, Purpose, Usage, Vector,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard},
};

type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Default, Clone)]
struct Recorder(Arc<Mutex<State>>);
#[derive(Default)]
struct State {
    abort_read: Option<(u32, ai_agent_sdk::embedding::Cancel)>,
    cache: BTreeMap<String, CacheEntry>,
    trace: Vec<Value>,
}

impl State {
    fn record_read(&mut self, key: &str) {
        self.trace.push(json!({"get":key}));
        let Some((remaining, signal)) = &mut self.abort_read else {
            return;
        };
        *remaining = remaining.saturating_sub(1);
        if *remaining == 0 {
            signal.cancel("stop");
        }
    }
}

impl Recorder {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn model(&self, scope: &str) -> Result<EmbeddingModel, ai_agent_sdk::embedding::EmbeddingError> {
        EmbeddingModel::builder("fake", "m")
            .dimensions(2)
            .concurrency(1)
            .limits(Limits {
                items: Some(1),
                ..Limits::default()
            })
            .cache(scope, Arc::new(self.clone()))
            .open(self.clone())
    }
}

impl EmbeddingCache for Recorder {
    fn get<'a>(&'a self, key: &'a str) -> CacheFuture<'a, Option<CacheEntry>> {
        Box::pin(async move {
            let mut state = self.state();
            state.record_read(key);
            state.cache.get(key).map(|entry| CacheEntry {
                space: entry.space.clone(),
                values: entry.values.clone(),
            })
        })
    }

    fn set<'a>(&'a self, key: &'a str, space: &'a str, values: &'a [f64]) -> CacheFuture<'a, ()> {
        Box::pin(async move {
            let mut state = self.state();
            state
                .trace
                .push(json!({"set":key,"entry":{"space":space,"values":values}}));
            state.cache.insert(
                key.to_owned(),
                CacheEntry {
                    space: space.to_owned(),
                    values: values.to_vec(),
                },
            );
        })
    }
}

impl EmbeddingProvider for Recorder {
    async fn embed_batch(&self, batch: EmbeddingBatch) -> Result<BatchResult, ProviderError> {
        assert_eq!(batch.items.len(), 1);
        let item = batch
            .items
            .first()
            .ok_or_else(|| ProviderError::new("BAD", "empty batch"))?;
        self.state()
            .trace
            .push(json!({"send":item.text.as_ref(),"index":item.index}));
        let width = u32::try_from(item.text.len()).map_err(|_| ProviderError::new("BAD", "large item"))?;
        let usage = (width != 3).then_some(Counters {
            input_tokens: Some(3),
            total_tokens: Some(5),
        });
        Ok(BatchResult {
            vectors: vec![Vector::new(item.index, vec![f64::from(width) + 0.5, 1.5])],
            usage,
            warnings: Vec::new(),
        })
    }
}

fn usage(report: &Usage) -> Value {
    let status = match report.status {
        Coverage::Complete => "complete",
        Coverage::Missing => "missing",
        Coverage::Partial => "partial",
    };
    let mut value = json!({"status":status,"batches":report.batches,"batchesWithUsage":report.batches_with_usage,
        "providerAttempts":report.provider_attempts,"inputsFromCache":report.inputs_from_cache,
        "inputsFromProvider":report.inputs_from_provider});
    if let (Some(tokens), Some(map)) = (report.tokens, value.as_object_mut()) {
        map.insert(
            "tokens".into(),
            json!({"inputTokens":tokens.input_tokens,"totalTokens":tokens.total_tokens}),
        );
    }
    value
}

fn result(model: &EmbeddingModel, reply: EmbeddingMany) -> Value {
    let profile = model.profile();
    let warnings = reply
        .warnings
        .iter()
        .map(|warning| json!({"code":warning.code,"message":warning.message,"itemIndexes":warning.item_indexes}))
        .collect::<Vec<_>>();
    json!({"embeddings":reply.vectors,"space":reply.space,"usage":usage(&reply.usage),"warnings":warnings,
    "profile":{
        "modelIdentity":profile.model_identity,"dimensions":profile.dimensions,
        "normalization":profile.normalization,"representation":profile.representation,
        "compatibilityIdentity":profile.compatibility_identity,
        "documentRecipeRevision":profile.document_recipe_revision,
        "queryRecipeRevision":profile.query_recipe_revision,"profileRevision":profile.profile_revision,
    }})
}

#[tokio::test]
async fn cache_invalidation_and_usage_match_typescript() -> Test {
    let store = Recorder::default();
    let model = store.model("tenant")?;
    let query = Purpose::RetrievalQuery;
    let mut calls = Vec::new();
    for values in [
        vec!["a", "bb"],
        vec!["bb", "a"],
        vec!["a", "ccc", "dddd"],
        vec!["a", "ccc"],
    ] {
        calls.push(result(&model, model.embed_many(values, query).await?));
    }
    let other = store.model("other")?;
    calls.push(result(&other, other.embed_many(["a"], query).await?));
    calls.push(result(
        &model,
        model.embed_many(["a"], Purpose::RetrievalDocument).await?,
    ));
    for entry in store.state().cache.values_mut() {
        entry.values = vec![999.0];
    }
    calls.push(result(&model, model.embed_many(["a"], query).await?));
    for entry in store.state().cache.values_mut() {
        entry.space = "obsolete".into();
    }
    calls.push(result(&model, model.embed_many(["a", "ccc"], query).await?));
    let fixture: Value = serde_json::from_str(include_str!("embedding_billing.json"))?;
    assert_eq!(fixture.get("trace"), Some(&json!(store.state().trace)));
    assert_eq!(fixture.get("calls"), Some(&json!(calls)));
    Ok(())
}

#[test]
fn counter_presence_and_validation_match_typescript() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("embedding_billing.json"))?;
    let rows = fixture
        .get("validations")
        .and_then(Value::as_array)
        .ok_or("validations")?;
    for row in rows {
        let value = row.get("value").ok_or("value")?;
        let counts = Counters {
            input_tokens: value.get("inputTokens").and_then(Value::as_u64),
            total_tokens: value.get("totalTokens").and_then(Value::as_u64),
        };
        assert_eq!(row.get("present"), Some(&json!(counts.is_reported())));
        let evidence = counts.validate()?;
        let invalid = evidence.invalid_fields.iter().map(|key| key.name()).collect::<Vec<_>>();
        let mut report = json!({"invalidFields":invalid,"complete":evidence.complete,"overflow":evidence.overflow});
        if let Some(tokens) = evidence.reported {
            let mut fields = json!({"inputTokens":tokens.input_tokens});
            if let Some(total) = tokens.total_tokens {
                fields
                    .as_object_mut()
                    .ok_or("tokens")?
                    .insert("totalTokens".into(), json!(total));
            }
            report
                .as_object_mut()
                .ok_or("report")?
                .insert("reported".into(), fields);
        }
        assert_eq!(row.get("result"), Some(&report));
    }
    let statuses = (0..4).map(|i| Coverage::classify(2, i).name()).collect::<Vec<_>>();
    assert_eq!(fixture.get("statuses"), Some(&json!(statuses)));
    Ok(())
}

#[path = "provider_peer/read.rs"]
mod provider_peer;

async fn serve(listener: &tokio::net::TcpListener, store: &Recorder) -> Test {
    use tokio::io::AsyncWriteExt;
    let (mut socket, _) = listener.accept().await?;
    let request = provider_peer::request(&mut socket).await?;
    assert_eq!(request.path, "/v1/embeddings");
    assert_eq!(
        request.headers.get("authorization").map(String::as_str),
        Some("Bearer offline")
    );
    store.state().trace.push(json!({"request":request.body}));
    let body = json!({
        "data":[{"index":1,"embedding":[5,12]},{"index":0,"embedding":[3,4]}],
        "usage":{"prompt_tokens":13,"total_tokens":13}
    })
    .to_string();
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    socket.write_all(head.as_bytes()).await?;
    socket.write_all(body.as_bytes()).await?;
    socket.shutdown().await?;
    Ok(())
}

fn coordinates(value: &mut Value) -> Test {
    let vector = serde_json::from_value::<Vec<f64>>(value.clone())?;
    *value = json!(vector);
    Ok(())
}

fn expected_http() -> Result<Value, Box<dyn std::error::Error>> {
    let fixture: Value = serde_json::from_str(include_str!("embedding_billing.json"))?;
    let mut expected = fixture.get("http").ok_or("HTTP comparison missing")?.clone();
    for name in ["/first/embeddings", "/second/embeddings"] {
        for row in expected.pointer_mut(name).and_then(Value::as_array_mut).ok_or("rows")? {
            coordinates(row)?;
        }
    }
    for event in expected.get_mut("trace").and_then(Value::as_array_mut).ok_or("calls")? {
        if let Some(row) = event.pointer_mut("/entry/values") {
            coordinates(row)?;
        }
    }
    Ok(expected)
}

#[tokio::test]
async fn cache_hits_prepare_credentials_without_sending_or_billing() -> Test {
    use ai_agent_sdk::embedding::{EmbeddingEndpoint, HttpEmbedding};
    let store = Recorder::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let mut endpoint = EmbeddingEndpoint::openai();
    endpoint.base_url = Some(format!("http://{}/v1", listener.local_addr()?));
    let log = store.clone();
    let provider = HttpEmbedding::new(endpoint, move || {
        log.state().trace.push(json!("key"));
        async { Ok("offline".into()) }
    })?;
    let model = EmbeddingModel::builder("openai", "text-embedding-3-small")
        .dimensions(2)
        .concurrency(1)
        .limits(Limits {
            items: Some(2),
            ..Limits::default()
        })
        .cache("http", Arc::new(store.clone()))
        .open(provider)?;
    let purpose = Purpose::RetrievalDocument;
    let (sent, first) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        tokio::join!(
            async {
                serve(&listener, &store).await?;
                serve(&listener, &store).await
            },
            model.embed_many(["hello", "é🦋", "more", "texts"], purpose)
        )
    })
    .await?;
    sent?;
    let first = result(&model, first?);
    let second = result(&model, model.embed_many(["é🦋", "hello"], purpose).await?);
    let actual = json!({"first":first,"second":second,"trace":store.state().trace});
    assert_eq!(actual, expected_http()?);
    Ok(())
}

use ai_agent_sdk::embedding::{RetryBackoff, RetryPolicy};
use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Default, Clone)]
struct Attempts {
    calls: Arc<AtomicU32>,
    failure: Option<&'static str>,
}

impl EmbeddingProvider for Attempts {
    async fn embed_batch(&self, batch: EmbeddingBatch) -> Result<BatchResult, ProviderError> {
        if self.calls.fetch_add(1, Ordering::SeqCst) == 0
            && let Some(code) = self.failure
        {
            return Err(ProviderError::new(code, "first call"));
        }
        let vectors = batch
            .items
            .iter()
            .map(|item| Vector::new(item.index, vec![1.0, 2.0]))
            .collect();
        Ok(BatchResult {
            vectors,
            ..Default::default()
        })
    }
}

async fn attempt(
    case: &str,
    failure: Option<&'static str>,
    retry: RetryPolicy,
) -> Result<Value, Box<dyn std::error::Error>> {
    let source = Attempts {
        failure,
        ..Default::default()
    };
    let mut builder = EmbeddingModel::builder("fake", "m").dimensions(2).retry(retry);
    if case == "space" {
        builder = builder.expected_space("unrelated-index");
    }
    let model = builder.open(source.clone())?;
    let answer = model.embed("a", Purpose::RetrievalQuery).await;
    let outcome = answer.as_ref().map_or_else(|error| error.code(), |_| "ok");
    Ok(json!({"calls":source.calls.load(Ordering::SeqCst),"outcome":outcome}))
}

#[tokio::test]
async fn retry_mode_is_independent_of_the_code_filter_and_delay() -> Test {
    let expected: Value = serde_json::from_str(include_str!("embedding_overrides.json"))?;
    for (case, failure, limit, delay) in [
        ("auth", Some("AUTH"), Some(u64::MAX), 1.0),
        ("missing", Some("RATE_LIMIT"), Some(0), 1.0),
        ("uncapped", Some("RATE_LIMIT"), Some(u64::MAX), 1.0),
        ("always", Some("AUTH"), None, 1.0),
        ("zero", None, Some(1), 0.0),
        ("zeroRetry", Some("RATE_LIMIT"), Some(1), 0.0),
        ("space", None, Some(1), 1.0),
    ] {
        let backoff = RetryBackoff {
            initial_delay: delay,
            max_delay: delay,
            jitter_ratio: 0.0,
        };
        let retry = RetryPolicy {
            max_retries: limit,
            retryable_codes: vec!["RATE_LIMIT".into()],
            backoff,
        };
        let actual = attempt(case, failure, retry).await?;
        assert_eq!(expected.get(case), Some(&actual), "{case}");
    }
    Ok(())
}

#[tokio::test]
async fn overlapping_calls_do_not_change_the_handle_space_requirement() -> Test {
    let query = Purpose::RetrievalQuery;
    let source = Attempts::default();
    let new_model = || EmbeddingModel::builder("fake", "m").dimensions(2);
    let reference = new_model().open(Attempts::default())?.embed("first", query).await?;
    let model = new_model().expected_space("other").open(source.clone())?;
    let valid = ai_agent_sdk::embedding::CallOptions {
        expected_space: Some(reference.space),
        ..Default::default()
    };
    let (left, right) = tokio::join!(model.embed_with(["left"], query, valid), model.embed("right", query));
    assert_eq!(left?.vectors.len(), 1);
    let refused = right.err().ok_or("missing admission failure")?;
    assert_eq!(refused.code(), "EMBEDDING_SPACE_INCOMPATIBLE");
    assert_eq!(source.calls.load(Ordering::SeqCst), 1);
    Ok(())
}

#[path = "embedding_billing/cache_cancel.rs"]
mod cache_cancel;

#[path = "embedding_billing/retry_stop.rs"]
mod retry_stop;
