use super::*;

#[test]
fn retry_is_driven_by_receipts_alone() -> Result<(), EmbeddingError> {
    let settings = Settings::new("mock", "m");
    let request = Request {
        settings,
        purpose: Some(Purpose::RetrievalQuery),
        space: None,
        custom_estimator: false,
    };
    let mut call = Call::new(request, vec![Input::text("text", false)?])?;
    let poll = || Receipt::Poll { cancelled: false };
    assert!(matches!(
        call.resume(poll())?,
        Effect::Send(Batch { id: 0, attempt: 1, .. })
    ));
    let failure = ProviderError::new("SERVER", "try again");
    let rejection = Receipt::Failed {
        batch: 0,
        failure,
        cancelled: false,
    };
    assert!(matches!(call.resume(rejection)?, Effect::Draw(0)));
    let draw = call.resume(Receipt::Drawn(0, 0.5))?;
    assert!(matches!(
        draw,
        Effect::Wait {
            batch: 0,
            delay_ms: 500.0,
            attempt: 1
        }
    ));
    finish_retry(call)
}

fn finish_retry(mut call: Call) -> Result<(), EmbeddingError> {
    let poll = || Receipt::Poll { cancelled: false };
    let waited = Receipt::Waited {
        batch: 0,
        elapsed_ms: 501.0,
        cancelled: false,
    };
    assert!(matches!(
        call.resume(waited)?,
        Effect::Send(Batch { id: 0, attempt: 2, .. })
    ));
    assert_eq!(call.waited_ms(), 501.0);
    let success = Receipt::Sent(0, vec![VectorFacts::read(0, &[1.0], false)]);
    assert!(matches!(call.resume(success)?, Effect::End(0, None)));
    assert!(matches!(call.resume(poll())?, Effect::Collect));
    let result = call.resume(Receipt::Usage(vec![None]))?;
    assert!(matches!(result, Effect::Finish(outcome)
        if outcome.usage.provider_attempts == 2 && outcome.usage.status == Coverage::Missing));
    Ok(())
}

#[test]
fn resolves_overrides_then_catalog_and_escapes_profile() {
    let limits = Limits {
        items: Some(1.0),
        tokens: Some(-1.0),
        bytes: None,
    };
    let catalog = Limits {
        items: Some(100.0),
        tokens: Some(3.0),
        bytes: Some(0.0),
    };
    assert_eq!(limits.resolve(catalog), [1.0, 3.0, 1_048_576.0]);
    let mut profile = Profile::new("p", "m|x");
    profile.post_processing = Some(("l2".to_owned(), "v|1".to_owned()));
    assert_eq!(profile.space(), r"emb:1|p:m\|x|0|dense-float32|unknown|l2:v\|1|1");
}

#[test]
fn cancelled_calls_reject_late_receipts() -> Result<(), EmbeddingError> {
    let request = Request {
        settings: Settings::new("mock", "m"),
        purpose: Some(Purpose::RetrievalQuery),
        space: None,
        custom_estimator: false,
    };
    let mut call = Call::new(request, vec![Input::text("text", false)?])?;
    assert!(matches!(
        call.resume(Receipt::Poll { cancelled: false })?,
        Effect::Send(_)
    ));
    assert!(matches!(
        call.resume(Receipt::Cancelled),
        Err(EmbeddingError::Cancelled(_))
    ));
    let fault = Receipt::Fault(None, EmbeddingError::Configuration("late".into()));
    assert!(call.resume(fault).is_err());
    let late = Receipt::Sent(0, vec![VectorFacts::read(0, &[1.0], false)]);
    assert!(call.resume(late).is_err());
    assert!(call.resume(Receipt::Poll { cancelled: false }).is_err());
    Ok(())
}
