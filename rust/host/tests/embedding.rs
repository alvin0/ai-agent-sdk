#[path = "embedding/evidence.rs"]
mod evidence;

use serde::Deserialize;
use serde_json::Value;
use std::error::Error;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Fixture {
    name: String,
    values: Vec<String>,
    max_items: u32,
    max_bytes: u32,
    usage: String,
    batches: Vec<Vec<u32>>,
    vectors: Vec<Vec<f64>>,
    usage_report: Value,
    warnings: Vec<Value>,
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

struct FixtureProvider {
    usage: String,
    batches: Arc<tokio::sync::Mutex<Vec<Vec<u32>>>>,
}

impl EmbeddingProvider for FixtureProvider {
    async fn embed_batch(&self, batch: EmbeddingBatch) -> Result<BatchResult, ProviderError> {
        let indexes = batch.items.iter().map(|item| item.index).collect();
        self.batches.lock().await.push(indexes);
        let mut vectors = Vec::new();
        let mut input = 0_u64;
        for item in batch.items.iter().rev() {
            let length = item.text.encode_utf16().count().div_ceil(4).max(1);
            input += u64::try_from(length).map_err(|_| ProviderError::new("error", "invalid length"))?;
            vectors.push(Vector::new(item.index, deterministic_vector(&item.text)));
        }
        let total = if self.usage == "inconsistent" {
            input.saturating_sub(1)
        } else {
            input
        };
        let usage = (self.usage != "absent").then_some(Counters {
            input_tokens: Some(input),
            total_tokens: Some(total),
        });
        Ok(BatchResult {
            vectors,
            usage,
            warnings: Vec::new(),
        })
    }
}

async fn replay(fixture: Fixture) -> Result<(), Box<dyn Error>> {
    let batches = Arc::default();
    let provider = FixtureProvider {
        usage: fixture.usage,
        batches: Arc::clone(&batches),
    };
    let model = EmbeddingModel::builder("fake", "parity")
        .dimensions(2)
        .concurrency(2)
        .limits(Limits {
            items: Some(fixture.max_items),
            bytes: Some(fixture.max_bytes),
            tokens: None,
        })
        .open(provider)?;
    let result = model.embed_many(fixture.values, DOCUMENT).await?;
    let (usage, warnings) = evidence::report(&result);
    assert_eq!(result.vectors, fixture.vectors, "{}", fixture.name);
    assert_eq!(*batches.lock().await, fixture.batches, "{}", fixture.name);
    assert_eq!(usage, fixture.usage_report, "{}", fixture.name);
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
    retried: AtomicUsize,
    pointer: Arc<AtomicUsize>,
    settled: Arc<tokio::sync::Mutex<Vec<u32>>>,
}

impl EmbeddingProvider for Mock {
    async fn embed_batch(&self, batch: EmbeddingBatch) -> Result<BatchResult, ProviderError> {
        let batch_start = batch.items.first().map_or(u32::MAX, |item| item.index);
        let mut vectors = Vec::new();
        for item in batch.items.into_iter().rev() {
            match item.text.as_ref() {
                "retry" if self.retried.fetch_add(1, Ordering::SeqCst) == 0 => {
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
        let count = vectors.iter().fold(0, |n, _| n + 1);
        self.settled.lock().await.push(batch_start);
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
            items: Some(32),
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
    assert_eq!(result.usage.tokens.and_then(|t| t.total_tokens), Some(256));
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
    cancel.cancel("stop");
    assert!(matches!(running.await?, Err(EmbeddingError::Cancelled(_))));
    assert_eq!(limiter.available_permits(), 1);
    model.embed("two", DOCUMENT).await?;
    Ok(())
}

struct Samples(Arc<AtomicUsize>);

impl ai_agent_sdk::Clock for Samples {
    fn now(&self) -> ai_agent_sdk::Moment {
        let n = self.0.fetch_add(1, Ordering::SeqCst);
        ai_agent_sdk::Moment {
            at: "2026-12-29T00:00:00Z".into(),
            elapsed_ms: if n == 0 { 0.0 } else { 1.0 },
        }
    }
}

impl ai_agent_sdk::Random for Samples {
    fn fill(&self, bytes: &mut [u8]) -> Result<(), ai_agent_sdk::Error> {
        self.0.fetch_add(1, Ordering::SeqCst);
        bytes.fill(0);
        Ok(())
    }
}

struct Transient(AtomicUsize);

impl EmbeddingProvider for Transient {
    async fn embed_batch(&self, batch: EmbeddingBatch) -> Result<BatchResult, ProviderError> {
        assert_eq!(batch.model.as_ref(), "m");
        assert_eq!(batch.dimensions, Some(1));
        assert_eq!(batch.purpose, DOCUMENT);
        assert_eq!(batch.truncation, Truncation::Reject);
        assert_eq!(batch.cancel.reason(), None);
        if self.0.fetch_add(1, Ordering::SeqCst) == 0 {
            return Err(ProviderError::new("SERVER", "temporary"));
        }
        Ok(BatchResult {
            vectors: vec![Vector::new(0, vec![1.0])],
            ..BatchResult::default()
        })
    }
}

#[tokio::test(flavor = "current_thread")]
async fn jitter_and_timer_use_the_shared_sdk_ports() -> Result<(), Box<dyn Error>> {
    let time = Arc::new(AtomicUsize::new(0));
    let draws = Arc::new(AtomicUsize::new(0));
    let mut retry = ai_agent_sdk::embedding::RetryPolicy::default();
    retry.backoff.initial_delay = 1.0;
    let model = EmbeddingModel::builder("p", "m")
        .dimensions(1)
        .retry(retry)
        .clock(Samples(time.clone()))
        .random(Samples(draws.clone()))
        .open(Transient(AtomicUsize::new(0)))?;
    model.embed("one", DOCUMENT).await?;
    assert_eq!(time.load(Ordering::SeqCst), 2);
    assert_eq!(draws.load(Ordering::SeqCst), 1);
    Ok(())
}

struct Interrupted;

impl EmbeddingProvider for Interrupted {
    async fn embed_batch(&self, _batch: EmbeddingBatch) -> Result<BatchResult, ProviderError> {
        std::panic::resume_unwind(Box::new("provider unwind"))
    }
}

#[tokio::test(flavor = "current_thread")]
async fn provider_unwinds_reach_the_requesting_task() -> Result<(), Box<dyn Error>> {
    let model = EmbeddingModel::builder("p", "m").open(Interrupted)?;
    let result = tokio::spawn(async move { model.embed("one", DOCUMENT).await }).await;
    let payload = result.err().ok_or("expected the task to unwind")?.try_into_panic()?;
    assert_eq!(payload.downcast_ref::<&str>(), Some(&"provider unwind"));
    Ok(())
}
