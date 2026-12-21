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
