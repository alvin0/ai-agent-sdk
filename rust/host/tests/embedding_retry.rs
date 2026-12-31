#[path = "embedding/rejection.rs"]
mod rejection;
use ai_agent_sdk::embedding::{ProviderError, RetryBackoff, RetryPolicy};
use serde::Deserialize;
use serde_json::Value;
use std::error::Error;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Fixture {
    name: String,
    code: String,
    retry_after: Option<f64>,
    options: Options,
    delays: Vec<f64>,
    attempts: usize,
    records: Vec<Value>,
    phase: String,
    retryable: Option<bool>,
    dispatch: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Options {
    max_retries: u64,
    backoff: Backoff,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Backoff {
    initial_delay_ms: f64,
    max_delay_ms: f64,
    jitter_ratio: f64,
}

async fn replay(fixture: Fixture) -> Result<(), Box<dyn Error>> {
    let config = fixture.options.backoff;
    let policy = RetryPolicy {
        max_retries: Some(fixture.options.max_retries),
        retryable_codes: vec!["SERVER".into(), "RATE_LIMIT".into()],
        backoff: RetryBackoff {
            initial_delay: config.initial_delay_ms,
            max_delay: config.max_delay_ms,
            jitter_ratio: config.jitter_ratio,
        },
    };
    let mut failure = ProviderError::new(fixture.code, "fixture failure");
    failure.retry_after_ms = fixture.retry_after;
    let outcome = rejection::replay_failure(policy, failure)?;
    assert_eq!(outcome.phase, fixture.phase, "{}", fixture.name);
    assert_eq!(outcome.retryable, fixture.retryable, "{}", fixture.name);
    assert_eq!(outcome.dispatch, fixture.dispatch, "{}", fixture.name);
    assert_eq!(outcome.records, fixture.records, "{}", fixture.name);
    assert_eq!(outcome.records.len(), fixture.attempts, "{}", fixture.name);
    assert_eq!(outcome.delays, fixture.delays, "{}", fixture.name);
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn replays_legacy_typescript_embedding_retries() -> Result<(), Box<dyn Error>> {
    let fixtures: Vec<Fixture> =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/embedding/retry.json"))?;
    for fixture in fixtures {
        replay(fixture).await?;
    }
    Ok(())
}
