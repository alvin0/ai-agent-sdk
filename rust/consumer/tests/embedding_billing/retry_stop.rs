//! Wait cancellation and skipped retry sends are different provider outcomes.
use super::Test;
use ai_agent_sdk::core::embedding::engine::{
    Call, Effect, EmbeddingError, Input, ProviderError, Purpose, Receipt, Request, Settings,
};

#[derive(serde::Deserialize)]
struct Case {
    phase: String,
    sends: Vec<bool>,
    message: String,
    code: String,
    indexes: Vec<u32>,
}

fn backoff() -> Result<Call, EmbeddingError> {
    let request = Request {
        settings: Settings::new("fake", "m"),
        purpose: Some(Purpose::RetrievalQuery),
        space: None,
        custom_estimator: false,
    };
    let mut call = Call::new(request, vec![Input::text("a", false)?])?;
    assert!(matches!(
        call.resume(Receipt::Poll { cancelled: false })?,
        Effect::Send(_)
    ));
    let failed = Receipt::Failed {
        batch: 0,
        failure: ProviderError::new("RATE_LIMIT", "first attempt"),
        cancelled: false,
    };
    assert!(matches!(call.resume(failed)?, Effect::Draw(0)));
    assert!(matches!(call.resume(Receipt::Drawn(0, 0.5))?, Effect::Wait { .. }));
    Ok(call)
}

#[test]
fn cancelled_retry_charges_only_the_failed_attempt() -> Test {
    for case in serde_json::from_str::<Vec<Case>>(include_str!("../embedding_retry_stop.json"))? {
        let mut call = backoff()?;
        let interrupted = case.phase == "waiting";
        let effect = call.resume(Receipt::Waited {
            batch: 0,
            elapsed_ms: 47.0,
            cancelled: interrupted,
        })?;
        let end = match effect {
            Effect::Send(batch) if !interrupted => call.resume(Receipt::Skipped(batch.id))?,
            other => other,
        };
        let Effect::End(0, Some(error)) = end else {
            return Err("expected the retry to end in cancellation".into());
        };
        assert_eq!(error.to_string(), case.message);
        assert_eq!(error.code(), case.code);
        assert_eq!(error.item_indexes(), case.indexes);
        assert_eq!(call.attempts(), u32::try_from(case.sends.len())?);
        assert_eq!(call.waited_ms(), 47.0);
        assert_eq!(call.resume(Receipt::Poll { cancelled: true }).err(), Some(error));
    }
    Ok(())
}
