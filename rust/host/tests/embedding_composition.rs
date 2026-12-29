#[path = "embedding/evidence.rs"]
mod evidence;

use ai_agent_sdk::embedding::{
    BatchResult, CacheEntry, CacheFuture, Counters, EmbeddingBatch, EmbeddingCache, EmbeddingModel, EmbeddingProvider,
    Limits, ProviderError, Purpose, RetryPolicy, Vector,
};
use serde::Deserialize;
use serde_json::Value;
use std::{collections::HashMap, error::Error, sync::Arc};
use tokio::sync::Mutex;
type TestResult = Result<(), Box<dyn Error>>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Fixture {
    seed: u32,
    values: Vec<String>,
    max_items: u32,
    max_bytes: u32,
    fail_attempt: usize,
    runs: Vec<Recording>,
}

#[derive(Deserialize)]
struct Recording {
    dispatches: Vec<Vec<u32>>,
    effects: Vec<(String, String, bool)>,
    embeddings: Vec<[f64; 2]>,
    usage: Value,
    warnings: Vec<Value>,
}

#[derive(Default)]
struct State {
    cache: HashMap<String, CacheEntry>,
    dispatches: Vec<Vec<u32>>,
    effects: Vec<(String, String, bool)>,
    attempts: usize,
}

struct Provider {
    state: Arc<Mutex<State>>,
    fail_attempt: usize,
}

impl EmbeddingProvider for Provider {
    async fn embed_batch(&self, batch: EmbeddingBatch) -> Result<BatchResult, ProviderError> {
        let mut state = self.state.lock().await;
        state
            .dispatches
            .push(batch.items.iter().map(|item| item.index).collect());
        state.attempts += 1;
        if state.attempts == self.fail_attempt {
            return Err(ProviderError::new("RATE_LIMIT", "temporary"));
        }
        let mut input = 0;
        let mut vectors = Vec::new();
        for item in batch.items.iter().rev() {
            let length = u32::try_from(item.text.encode_utf16().count())
                .map_err(|_| ProviderError::new("length", "text too long"))?;
            input += u64::from(length.div_ceil(4).max(1));
            vectors.push(Vector::new(item.index, vec![f64::from(item.index), f64::from(length)]));
        }
        Ok(BatchResult {
            vectors,
            usage: Some(Counters {
                input_tokens: Some(input),
                total_tokens: Some(input),
            }),
            warnings: Vec::new(),
        })
    }
}

struct Store(Arc<Mutex<State>>);

impl EmbeddingCache for Store {
    fn get<'a>(&'a self, key: &'a str) -> CacheFuture<'a, Option<CacheEntry>> {
        Box::pin(async move {
            let mut state = self.0.lock().await;
            let hit = state.cache.get(key).map(|entry| CacheEntry {
                space: entry.space.clone(),
                values: entry.values.clone(),
            });
            state.effects.push(("get".into(), key.into(), hit.is_some()));
            hit
        })
    }
    fn set<'a>(&'a self, key: &'a str, space: &'a str, values: &'a [f64]) -> CacheFuture<'a, ()> {
        Box::pin(async move {
            let mut state = self.0.lock().await;
            let previous = state.cache.insert(
                key.into(),
                CacheEntry {
                    space: space.into(),
                    values: values.to_vec(),
                },
            );
            state.effects.push(("set".into(), key.into(), previous.is_some()));
        })
    }
}

async fn replay(fixture: Fixture) -> TestResult {
    let state = Arc::new(Mutex::new(State::default()));
    let provider = Provider {
        state: state.clone(),
        fail_attempt: fixture.fail_attempt,
    };
    let mut retry = RetryPolicy::default();
    retry.backoff.initial_delay = 1.0;
    let model = EmbeddingModel::builder("fake", "composition")
        .dimensions(2)
        .concurrency(1)
        .limits(Limits {
            items: Some(fixture.max_items),
            bytes: Some(fixture.max_bytes),
            tokens: None,
        })
        .cache("parity", Arc::new(Store(state.clone())))
        .retry(retry)
        .open(provider)?;
    for run in fixture.runs {
        let outcome = model
            .embed_many(fixture.values.iter().map(String::as_str), Purpose::RetrievalDocument)
            .await?;
        let (usage, warnings) = evidence::report(&outcome);
        let mut state = state.lock().await;
        assert_eq!(outcome.vectors, run.embeddings, "seed {}", fixture.seed);
        assert_eq!(usage, run.usage, "seed {}", fixture.seed);
        assert_eq!(warnings, run.warnings, "seed {}", fixture.seed);
        assert_eq!(state.dispatches, run.dispatches, "seed {}", fixture.seed);
        assert_eq!(state.effects, run.effects, "seed {}", fixture.seed);
        state.dispatches.clear();
        state.effects.clear();
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn replays_seeded_typescript_composition_embedding_schedules() -> TestResult {
    let fixtures: Vec<Fixture> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/embedding/composition.json"
    ))?;
    for fixture in fixtures {
        replay(fixture).await?;
    }
    Ok(())
}
