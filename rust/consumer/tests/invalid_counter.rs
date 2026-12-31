//! Invalid counters are unusable for provider billing.
use ai_agent_sdk::{Agent, AttemptDispatch, AttemptStatus, Chunk, Finish, ModelRequest, Usage};
use futures_util::stream;
use serde_json::{Value, json};

#[tokio::test]
async fn no_usable_counter_means_missing_coverage() -> Result<(), Box<dyn std::error::Error>> {
    let data: Value = serde_json::from_str(include_str!("limit_decisions.json"))?;
    let invalid = data.get("invalid").ok_or("recording")?;
    let provider = |request: ModelRequest| {
        // Rust cannot express negative token counts. The first integer past the safe range is invalid too.
        let mut bad = Usage::default();
        bad.input_tokens = Some(9_007_199_254_740_992);
        request.record_provider_attempt(AttemptStatus::Success, AttemptDispatch::Sent, bad);
        stream::iter([Ok(Chunk::Usage(bad)), Ok(Chunk::Finish(Finish::Stop))])
    };
    let mut session = Agent::builder("a")
        .instructions("go")
        .model("p", "gpt-6-luna")
        .compaction(None)
        .build()?
        .session()
        .model_provider("p", provider)
        .open()?;
    assert!(
        matches!(session.run("go").await, Err(ai_agent_sdk::Error::Model{code,..}) if code=="INVALID_MODEL_STREAM")
    );
    let report = session.last_report().ok_or("report")?;
    let attempt = report.attempts.first().ok_or("billed attempt")?;
    assert_eq!(Some(&json!(attempt.coverage)), invalid.get("coverage"));
    assert_eq!(Some(&json!(report.usage_report().coverage())), invalid.get("usage"));
    Ok(())
}
