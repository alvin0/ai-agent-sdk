use ai_agent_sdk::{
    TokioHost,
    core::{
        embedding::task::{EmbeddingCall, run},
        io::{AbortSignal, HostError, Value},
    },
};
use serde::Deserialize;
use serde_json::json;
use std::{cell::RefCell, error::Error, io, rc::Rc};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Fixture {
    name: String,
    values: Vec<String>,
    max_items: f64,
    max_bytes: f64,
    usage: String,
    batches: Vec<Vec<u32>>,
    vectors: Vec<Vec<f64>>,
    usage_report: UsageReport,
    warnings: Vec<Value>,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct UsageReport {
    status: String,
    tokens: Option<Tokens>,
    batches: f64,
    batches_with_usage: f64,
    provider_attempts: f64,
    inputs_from_cache: f64,
    inputs_from_provider: f64,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Tokens {
    input_tokens: f64,
    total_tokens: Option<f64>,
}

#[derive(Deserialize)]
struct Plan {
    start: u32,
    end: u32,
}

fn deterministic_vector(text: &str) -> Vec<f64> {
    let state = text.encode_utf16().fold(2_166_136_261_u32, |hash, unit| {
        (hash ^ u32::from(unit)).wrapping_mul(16_777_619)
    });
    let mut state = if state == 0 { 1 } else { state };
    (0..2)
        .map(|_| {
            state = (state ^ (state >> 15)).wrapping_mul(2_246_822_519);
            f64::from(state) / 2_147_483_648.0 - 1.0
        })
        .collect()
}

fn callback_error(error: impl std::fmt::Display) -> HostError {
    HostError::Other(error.to_string())
}

#[derive(Default)]
struct Evidence {
    batches: Vec<Vec<u32>>,
    vectors: Vec<Vec<Vec<f64>>>,
    counters: Vec<Value>,
}

fn measure(texts: &[String], payload: &Value) -> Result<Value, HostError> {
    let index: u32 = serde_json::from_value(payload.clone()).map_err(callback_error)?;
    let text = texts
        .get(index as usize)
        .ok_or_else(|| callback_error("missing input"))?;
    Ok(json!({ "bytes": text.len(), "tokens": text.len().div_ceil(4) }))
}

fn embed(fixture: &Fixture, evidence: &mut Evidence, payload: Value) -> Result<Value, HostError> {
    let Plan { start, end } = serde_json::from_value(payload).map_err(callback_error)?;
    let indexes = (start..end).collect::<Vec<_>>();
    let vectors = indexes.iter().rev().copied().collect::<Vec<_>>();
    let texts = fixture
        .values
        .get(start as usize..end as usize)
        .ok_or_else(|| callback_error("missing batch"))?;
    evidence.batches.push(indexes.clone());
    evidence
        .vectors
        .push(texts.iter().rev().map(|text| deterministic_vector(text)).collect());
    let input: usize = texts
        .iter()
        .map(|text| text.encode_utf16().count().div_ceil(4).max(1))
        .sum();
    evidence.counters.push(match fixture.usage.as_str() {
        "absent" => Value::Null,
        "inconsistent" => json!({ "input": input, "total": input.saturating_sub(1) }),
        _ => json!({ "input": input, "total": input }),
    });
    Ok(json!({ "attempts": 1, "indexes": indexes, "vectors": vectors }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Outcome {
    vectors: Vec<VectorRef>,
    usage: UsageReport,
    usage_warnings: Vec<WarningRef>,
}

#[derive(Deserialize)]
struct VectorRef {
    batch: usize,
    position: usize,
}

#[derive(Deserialize)]
struct WarningRef {
    batch: usize,
    code: u8,
}

fn warning(reference: WarningRef, evidence: &Evidence) -> Value {
    let (code, message) = if reference.code == 1 {
        (
            "usage-unreported",
            "provider reported no usage for this batch; no token count was assumed",
        )
    } else {
        (
            "usage-malformed",
            "provider reported usage that could not be read as embedding token counts",
        )
    };
    json!({ "code": code, "message": message, "itemIndexes": evidence.batches.get(reference.batch) })
}

async fn replay(fixture: Fixture) -> Result<(), Box<dyn Error>> {
    let fixture = Rc::new(fixture);
    let evidence = Rc::new(RefCell::new(Evidence::default()));
    let measure_fixture = Rc::clone(&fixture);
    let embed_fixture = Rc::clone(&fixture);
    let embed_evidence = Rc::clone(&evidence);
    let usage_evidence = Rc::clone(&evidence);
    let host = TokioHost::new()?
        .with_callback("batchBoundary", async |_, _| Ok(Value::Null))
        .with_callback("measure", async move |payload, _| {
            measure(&measure_fixture.values, &payload)
        })
        .with_callback("embedBatch", async move |payload, _| {
            embed(&embed_fixture, &mut embed_evidence.borrow_mut(), payload)
        })
        .with_callback("usage", async move |_, _| Ok(json!(usage_evidence.borrow().counters)));
    let count = u32::try_from(fixture.values.len())?;
    let call = EmbeddingCall {
        input_count: count,
        pending_count: count,
        concurrency: 2,
        max_items: Some(fixture.max_items),
        max_tokens: None,
        max_bytes: Some(fixture.max_bytes),
        cached_indexes: Vec::new(),
    };
    let result = run(&host, call, &AbortSignal::default())
        .await
        .map_err(|error| io::Error::other(error.to_string()))?;
    let outcome: Outcome = serde_json::from_value(result)?;
    let evidence = evidence.borrow();
    let vectors = outcome
        .vectors
        .iter()
        .map(|reference| {
            evidence
                .vectors
                .get(reference.batch)
                .and_then(|batch| batch.get(reference.position))
                .ok_or_else(|| io::Error::other("invalid vector reference"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let warnings = outcome
        .usage_warnings
        .into_iter()
        .map(|reference| warning(reference, &evidence))
        .collect::<Vec<_>>();
    assert_eq!(vectors, fixture.vectors.iter().collect::<Vec<_>>(), "{}", fixture.name);
    assert_eq!(evidence.batches, fixture.batches, "{}", fixture.name);
    assert_eq!(outcome.usage, fixture.usage_report, "{}", fixture.name);
    assert_eq!(warnings, fixture.warnings, "{}", fixture.name);
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn replays_legacy_typescript_embedding_batches() -> Result<(), Box<dyn Error>> {
    let fixtures: Vec<Fixture> =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/embedding/batches.json"))?;
    for fixture in fixtures {
        replay(fixture).await?;
    }
    Ok(())
}

use ai_agent_sdk::embedding::{
    BatchResult, CacheEntry, CacheFuture, CallOptions, Cancel, Counters, Coverage, EmbeddingBatch, EmbeddingCache,
    EmbeddingError, EmbeddingModel, EmbeddingProvider, Limits, ProviderError, Purpose, Truncation, Vector,
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[derive(Default)]
struct Mock {
    pointer: Arc<AtomicUsize>,
    settled: Arc<tokio::sync::Mutex<Vec<u32>>>,
}

impl EmbeddingProvider for Mock {
    async fn embed_batch(&self, batch: EmbeddingBatch) -> Result<BatchResult, ProviderError> {
        let mut vectors = Vec::new();
        for item in batch.items.into_iter().rev() {
            match item.text.as_ref() {
                "retry" if batch.attempt == 1 => {
                    let mut failure = ProviderError::new("SERVER", "transient");
                    failure.retry_after_ms = Some(5.0);
                    return Err(failure);
                }
                "block" => std::future::pending::<()>().await,
                "slow" => tokio::time::sleep(std::time::Duration::from_millis(15)).await,
                _ => {}
            }
            let second = if item.text.as_ref() == "bad" { f64::NAN } else { -0.0 };
            let mut v = Vector::new(item.index, vec![f64::from(item.index), second]);
            v.truncated = item.text.as_ref() == "short";
            self.pointer.store(v.values.as_ptr().addr(), Ordering::SeqCst);
            vectors.push(v);
        }
        let count = vectors.iter().fold(0.0, |n, _| n + 1.0);
        self.settled.lock().await.push(batch.batch_index);
        Ok(BatchResult {
            vectors,
            usage: Some(Counters {
                input_tokens: Some(count),
                total_tokens: Some(count),
            }),
            warnings: Vec::new(),
        })
    }
}

const DOCUMENT: Purpose = Purpose::RetrievalDocument;

#[tokio::test(flavor = "current_thread")]
async fn owns_the_provider_allocation_and_retries_after_waiting() -> Result<(), Box<dyn Error>> {
    let mock = Mock::default();
    let pointer = mock.pointer.clone();
    let model = EmbeddingModel::builder("mock", "m-1").dimensions(2).open(mock)?;
    let start = std::time::Instant::now();
    let result = model.embed("retry", DOCUMENT).await?;
    assert!(start.elapsed() >= std::time::Duration::from_millis(5));
    assert_eq!(result.values.as_ptr().addr(), pointer.load(Ordering::SeqCst));
    assert!(result.to_f32().last().is_some_and(|v| v.is_sign_negative()));
    assert_eq!(result.usage.provider_attempts, 2);
    assert_eq!(result.space, "emb:1|mock:m-1|2|dense-float32|unknown|none|1");
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn reorders_concurrent_batches_and_vectors() -> Result<(), Box<dyn Error>> {
    let mock = Mock::default();
    let settled = mock.settled.clone();
    let model = EmbeddingModel::builder("mock", "m")
        .dimensions(2)
        .concurrency(4)
        .truncation(Truncation::Allow)
        .limits(Limits {
            items: Some(32.0),
            ..Limits::default()
        })
        .open(mock)?;
    let texts = ["slow", "short"].into_iter().chain(std::iter::repeat_n("other", 254));
    let result = model.embed_many(texts, DOCUMENT).await?;
    assert_ne!(settled.lock().await.first(), Some(&0));
    assert_eq!(result.vectors.len(), 256);
    for (n, v) in (0..).zip(result.vectors) {
        assert_eq!(v, [f64::from(n), -0.0]);
    }
    assert_eq!(result.usage.inputs_from_provider, 256);
    assert_eq!(result.usage.batches, 8);
    assert_eq!(result.usage.status, Coverage::Complete);
    assert_eq!(result.usage.tokens.and_then(|t| t.total_tokens), Some(256.0));
    assert!(result.warnings.first().is_some_and(|w| w.item_indexes == [1]));
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn reports_the_invalid_item_and_coordinate() -> Result<(), Box<dyn Error>> {
    let model = EmbeddingModel::builder("mock", "m").open(Mock::default())?;
    let result = model.embed_many(["good", "bad"], DOCUMENT).await;
    assert!(matches!(result, Err(EmbeddingError::InvalidVector(i))
        if i.item_indexes == [1] && i.position == Some(1) && i.code == "EMBEDDING_VECTOR_VALUE_INVALID"));
    Ok(())
}

#[derive(Default)]
struct Store(tokio::sync::Mutex<std::collections::HashMap<String, CacheEntry>>);

impl EmbeddingCache for Store {
    fn get<'a>(&'a self, key: &'a str) -> CacheFuture<'a, Option<CacheEntry>> {
        Box::pin(async move { self.0.lock().await.remove(key) })
    }

    fn set<'a>(&'a self, key: &'a str, space: &'a str, values: &'a [f64]) -> CacheFuture<'a, ()> {
        Box::pin(async move {
            self.0.lock().await.insert(
                key.to_owned(),
                CacheEntry {
                    space: space.into(),
                    values: values.to_vec(),
                },
            );
        })
    }
}

#[tokio::test(flavor = "current_thread")]
async fn separates_hits_misses_and_recipes() -> Result<(), Box<dyn Error>> {
    let store = Arc::new(Store::default());
    let model = EmbeddingModel::builder("mock", "m")
        .cache("tenant", store)
        .open(Mock::default())?;
    model.embed("one", DOCUMENT).await?;
    let mixed = model.embed_many(["two", "one"], DOCUMENT).await?;
    assert_eq!(mixed.usage.inputs_from_cache, 1);
    assert_eq!(mixed.usage.inputs_from_provider, 1);
    assert_eq!(mixed.vectors, [vec![0.0, -0.0], vec![0.0, -0.0]]);
    let query = model.embed("two", Purpose::RetrievalQuery).await?;
    assert_eq!(query.usage.inputs_from_cache, 0);
    assert_eq!(model.embed("two", DOCUMENT).await?.usage.batches, 0);
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn cancellation_drops_inflight_work_and_releases_shared_capacity() -> Result<(), Box<dyn Error>> {
    let limiter = Arc::new(tokio::sync::Semaphore::new(1));
    let model = EmbeddingModel::builder("mock", "m")
        .limiter(limiter.clone())
        .open(Mock::default())?;
    let cancel = Cancel::default();
    let options = CallOptions {
        cancel: cancel.clone(),
        ..CallOptions::default()
    };
    let other = model.clone();
    let running = tokio::spawn(async move { other.embed_with(["block"], DOCUMENT, options).await });
    while limiter.available_permits() > 0 {
        tokio::task::yield_now().await;
    }
    cancel.cancel();
    assert!(matches!(running.await?, Err(EmbeddingError::Cancelled(_))));
    assert_eq!(limiter.available_permits(), 1);
    model.embed("two", DOCUMENT).await?;
    Ok(())
}
