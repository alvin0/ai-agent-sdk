//! Replay the TypeScript attempts by driving the SDK's effect stream directly.
use ai_agent_sdk::core::embedding::engine::{
    Call, Effect, EmbeddingError, Input, ProviderError, Purpose, Receipt, Request, RetryPolicy, Settings, VectorFacts,
};
use serde_json::{Value, json};
use std::{error::Error, io};

#[derive(Default)]
pub(super) struct Replay {
    pub records: Vec<Value>,
    pub delays: Vec<f64>,
    pub phase: String,
    pub dispatch: Option<String>,
    pub retryable: Option<bool>,
    pub failure: Option<ProviderError>,
}

pub(super) fn replay_failure(policy: RetryPolicy, failure: ProviderError) -> Result<Replay, Box<dyn Error>> {
    let mut settings = Settings::new("fake", "test");
    settings.retry = policy;
    let request = Request {
        settings,
        purpose: Some(Purpose::RetrievalDocument),
        space: None,
        custom_estimator: false,
    };
    let mut call = Call::new(request, vec![Input::text("test", false)?])?;
    let mut replay = Replay::default();
    let mut receipt = Receipt::Poll { cancelled: false };
    loop {
        receipt = match call.resume(receipt) {
            Ok(Effect::Send(batch)) if batch.attempt == 1 => {
                replay.records.push(json!({
                    "attempt":batch.attempt,"outcome":"failure","dispatch":"unknown","failureCode":failure.code
                }));
                Receipt::Failed {
                    batch: batch.id,
                    failure: failure.clone(),
                    cancelled: false,
                }
            }
            Ok(Effect::Send(batch)) => {
                replay
                    .records
                    .push(json!({"attempt":batch.attempt,"outcome":"success","dispatch":"sent"}));
                Receipt::Sent(batch.id, vec![VectorFacts::read(0, &[1.0], false)])
            }
            Ok(Effect::Draw(id)) => Receipt::Drawn(id, 0.25),
            Ok(Effect::Wait { batch, delay_ms, .. }) => {
                replay.delays.push(delay_ms);
                Receipt::Waited {
                    batch,
                    elapsed_ms: delay_ms,
                    cancelled: false,
                }
            }
            Ok(Effect::End(..)) => Receipt::Poll { cancelled: false },
            Ok(Effect::Collect) => Receipt::Usage(vec![None]),
            Ok(Effect::Finish(outcome)) => {
                assert_eq!(usize::try_from(outcome.usage.provider_attempts)?, replay.records.len());
                replay.phase = "succeeded".into();
                return Ok(replay);
            }
            Err(EmbeddingError::Provider(error)) => {
                assert_eq!(usize::try_from(call.attempts())?, replay.records.len());
                replay.phase = "failed".into();
                replay.dispatch = Some("unknown".into());
                replay.retryable = Some(error.retryable);
                replay.failure = Some(error);
                return Ok(replay);
            }
            Err(error) => return Err(error.into()),
            Ok(_) => return Err(io::Error::other("unexpected replay effect").into()),
        };
    }
}
