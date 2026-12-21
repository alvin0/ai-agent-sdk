use ai_agent_sdk::{
    TokioHost,
    core::{
        composition::dispatch,
        embedding::task::{RetryInput, run_prepared, run_retry},
        io::{AbortSignal, HostError},
    },
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{cell::RefCell, collections::BTreeMap, error::Error, io, rc::Rc};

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
    dispatches: Vec<Vec<usize>>,
    effects: Vec<(String, String, bool)>,
    embeddings: Vec<[usize; 2]>,
    usage: Usage,
    warnings: Vec<Value>,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Usage {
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
    total_tokens: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Outcome {
    vectors: Vec<Option<VectorRef>>,
    usage: Usage,
    usage_warnings: Vec<Value>,
}

#[derive(Deserialize)]
struct VectorRef {
    batch: usize,
    position: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Plan {
    batch_index: usize,
    start: usize,
    end: usize,
}

struct Batch {
    indexes: Vec<usize>,
    usage: Value,
}

#[derive(Default)]
struct State {
    cache: BTreeMap<usize, [usize; 2]>,
    pending: Vec<usize>,
    batches: BTreeMap<usize, Batch>,
    dispatches: Vec<Vec<usize>>,
    effects: Vec<(String, String, bool)>,
    attempts: usize,
}

type TestResult<T = ()> = Result<T, Box<dyn Error>>;
type StateRef = Rc<RefCell<State>>;

fn io_error(error: Value) -> io::Error {
    io::Error::other(error.to_string())
}

fn host_error(error: impl std::fmt::Display) -> HostError {
    HostError::Other(error.to_string())
}

fn key(text: &str) -> Result<String, HostError> {
    let value = dispatch(
        "embeddingCacheKeyFields",
        &json!("retrieval-document"),
        &mut |kind, _| {
            Ok(match kind {
                "recipe" => json!("1"),
                "prefix" => json!(["parity", "fake:composition", null, "1", "2", null, null]),
                "content" => json!(["text", text]),
                _ => Value::Null,
            })
        },
    )
    .map_err(host_error)?;
    value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| host_error("missing embedding cache key"))
}

async fn batch(fixture: &Fixture, state: &StateRef, payload: Value) -> Result<Value, HostError> {
    let plan: Plan = serde_json::from_value(payload).map_err(host_error)?;
    let indexes = state
        .borrow()
        .pending
        .get(plan.start..plan.end)
        .ok_or_else(|| host_error("missing batch inputs"))?
        .to_vec();
    let settings: RetryInput = serde_json::from_value(json!({
        "policy": {"mode": "normal", "maxRetries": 1, "retryableCodes": ["RATE_LIMIT"],
                   "initialDelayMs": 1, "maxDelayMs": 1, "jitterRatio": 0},
        "customSleep": false, "separateRequestSignal": false, "succeeded": false,
    }))
    .map_err(host_error)?;
    let attempted = Rc::clone(state);
    let dispatched = indexes.clone();
    let fail_attempt = fixture.fail_attempt;
    let host = TokioHost::new()?
        .with_callback("attempt", async move |_, _| {
            let mut state = attempted.borrow_mut();
            state.dispatches.push(dispatched.clone());
            state.attempts += 1;
            if state.attempts == fail_attempt {
                return Err(HostError::Callback(
                    json!({"failureCode": "RATE_LIMIT", "dispatch": "unknown"}),
                ));
            }
            Ok(json!("sent"))
        })
        .with_callback("random", async |_, _| Ok(json!(0.25)))
        .with_callback("retry", async |_, _| Ok(Value::Null));
    let retry = run_retry(&host, settings, &AbortSignal::default())
        .await
        .map_err(host_error)?;
    let attempts = retry.get("records").and_then(Value::as_array).map_or(0, Vec::len);
    let input: usize = indexes
        .iter()
        .filter_map(|index| fixture.values.get(*index))
        .map(|value| value.encode_utf16().count().div_ceil(4).max(1))
        .sum();
    let vectors = indexes.iter().rev().copied().collect::<Vec<_>>();
    state.borrow_mut().batches.insert(
        plan.batch_index,
        Batch {
            indexes: vectors.clone(),
            usage: json!({"input": input, "total": input}),
        },
    );
    Ok(json!({"attempts": attempts, "vectors": vectors, "indexes": indexes}))
}

fn vector(fixture: &Fixture, index: usize) -> Result<[usize; 2], HostError> {
    let text = fixture.values.get(index).ok_or_else(|| host_error("missing text"))?;
    Ok([index, text.encode_utf16().count()])
}

fn make_host(fixture: &Rc<Fixture>, state: &StateRef) -> Result<TokioHost, HostError> {
    let prepared = Rc::clone(fixture);
    let partition = Rc::clone(state);
    let measure = (Rc::clone(fixture), Rc::clone(state));
    let embed = (Rc::clone(fixture), Rc::clone(state));
    let usage = Rc::clone(state);
    Ok(cache_host(TokioHost::new()?, fixture, state)
        .with_callback("prepare", async move |_, _| {
            Ok(json!({
                "inputCount": prepared.values.len(), "pendingCount": prepared.values.len(),
                "concurrency": 1, "cachedIndexes": [], "cache": true,
                "maxItems": prepared.max_items, "maxBytes": prepared.max_bytes,
            }))
        })
        .with_callback("partition", async move |payload, _| {
            partition.borrow_mut().pending = serde_json::from_value(payload).map_err(host_error)?;
            Ok(Value::Null)
        })
        .with_callback("measure", async move |payload, _| {
            let position: usize = serde_json::from_value(payload).map_err(host_error)?;
            let state = measure.1.borrow();
            let text = state
                .pending
                .get(position)
                .and_then(|index| measure.0.values.get(*index))
                .ok_or_else(|| host_error("missing measurement"))?;
            Ok(json!({"bytes": text.len(), "tokens": text.len().div_ceil(4)}))
        })
        .with_callback("batchBoundary", async |_, _| Ok(Value::Null))
        .with_callback("embedBatch", async move |payload, _| {
            batch(&embed.0, &embed.1, payload).await
        })
        .with_callback("completeBatch", async |_, _| Ok(Value::Null))
        .with_callback("usage", async move |payload, _| {
            let ordinals: Vec<usize> = serde_json::from_value(payload).map_err(host_error)?;
            let state = usage.borrow();
            let claims: Vec<_> = ordinals
                .iter()
                .filter_map(|batch| state.batches.get(batch))
                .map(|batch| &batch.usage)
                .collect();
            Ok(json!(claims))
        }))
}

fn cache_host(host: TokioHost, fixture: &Rc<Fixture>, state: &StateRef) -> TokioHost {
    let reads = (Rc::clone(fixture), Rc::clone(state));
    let writes = (Rc::clone(fixture), Rc::clone(state));
    host.with_callback("cacheRead", async move |payload, _| {
        let index: usize = serde_json::from_value(payload).map_err(host_error)?;
        let text = reads
            .0
            .values
            .get(index)
            .ok_or_else(|| host_error("missing read text"))?;
        let mut state = reads.1.borrow_mut();
        let hit = state.cache.contains_key(&index);
        state.effects.push(("get".into(), key(text)?, hit));
        Ok(json!(hit))
    })
    .with_callback("cacheWrite", async move |payload, _| {
        let [batch, position]: [usize; 2] = serde_json::from_value(payload).map_err(host_error)?;
        let mut state = writes.1.borrow_mut();
        let index = index_for(&state, batch, position)?;
        let text = writes
            .0
            .values
            .get(index)
            .ok_or_else(|| host_error("missing write text"))?;
        let previous = state.cache.insert(index, vector(&writes.0, index)?);
        state.effects.push(("set".into(), key(text)?, previous.is_some()));
        Ok(Value::Null)
    })
}

fn index_for(state: &State, batch: usize, position: usize) -> Result<usize, HostError> {
    state
        .batches
        .get(&batch)
        .and_then(|batch| batch.indexes.get(position))
        .copied()
        .ok_or_else(|| host_error("missing batch vector"))
}

async fn replay(fixture: Fixture) -> TestResult {
    let fixture = Rc::new(fixture);
    let state = Rc::new(RefCell::new(State::default()));
    let host = make_host(&fixture, &state)?;
    for run in &fixture.runs {
        let value = run_prepared(&host, &AbortSignal::default()).await.map_err(io_error)?;
        let outcome: Outcome = serde_json::from_value(value)?;
        let mut state = state.borrow_mut();
        let vectors = outcome
            .vectors
            .iter()
            .enumerate()
            .map(|(index, reference)| {
                if let Some(reference) = reference {
                    vector(&fixture, index_for(&state, reference.batch, reference.position)?)
                } else {
                    state
                        .cache
                        .get(&index)
                        .copied()
                        .ok_or_else(|| host_error("missing cached vector"))
                }
            })
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(vectors, run.embeddings, "seed {}", fixture.seed);
        assert_eq!(outcome.usage, run.usage, "seed {}", fixture.seed);
        assert_eq!(outcome.usage_warnings, run.warnings, "seed {}", fixture.seed);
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
