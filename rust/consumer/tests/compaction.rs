//! Exercise compaction through the public session API and real provider dispatch.
mod common;

use ai_agent_sdk::{Compaction, Error, ModelRequest, SessionBuilder};
use common::{Test, answer, helper};
use std::time::Duration;

fn configured() -> Result<SessionBuilder, Error> {
    let agent = helper()
        .memory(false)
        .context_window(32_000)
        .compaction(Some(Compaction {
            auto: false,
            summarization_provider: Some("summary".into()),
            summarization_model: Some("abridge".into()),
            summarization_effort: Some("low".into()),
            max_summary_tokens: 777,
            ..Default::default()
        }))
        .build()?;
    Ok(agent
        .session()
        .model_provider("mock", |_| futures_util::stream::iter(answer().into_iter().map(Ok))))
}

#[tokio::test]
async fn manual_summary_uses_its_registered_route_and_generation_limits() -> Test {
    assert!(matches!(configured()?.open(), Err(Error::Config { .. })));
    let mut session = configured()?
        .model_provider("summary", |request: ModelRequest| {
            assert_eq!(request.provider, "summary");
            assert_eq!(request.model, "abridge");
            assert_eq!(request.max_tokens, Some(777));
            assert_eq!(request.reasoning_effort.as_deref(), Some("low"));
            assert!(common::request_view(request).to_string().contains(common::QUESTION));
            futures_util::stream::iter(answer().into_iter().map(Ok))
        })
        .open()?;
    for _ in 0..4 {
        session
            .run(format!("{} {}", common::QUESTION, "detail ".repeat(400)))
            .await?;
    }
    let result = session
        .compact(Duration::from_secs(1))
        .await?
        .ok_or("missing summary")?;
    assert_eq!(result.summary, "21 C");
    assert_eq!(result.provider, "summary");
    assert_eq!(result.model, "abridge");
    assert_eq!(result.replaced, result.shadowed_seqs.len());
    assert_eq!(result.trigger.kind(), "manual");
    assert!(result.estimated_tokens_before > result.estimated_tokens_after);
    assert!(result.estimated_non_compactable_tokens <= result.estimated_tokens_after);
    assert_eq!(result.threshold_tokens, Some(25_600));
    assert!(result.backoff_reason.is_none());
    assert!(result.cooldown_steps.is_none());
    let mut disabled = configured()?.compaction(None).restore(session.snapshot()?)?;
    assert!(disabled.compact(Duration::from_secs(1)).await?.is_none());
    Ok(())
}

#[test]
fn invalid_compaction_settings_are_rejected_before_opening_the_model() -> Test {
    for policy in [
        Compaction {
            threshold_ratio: f64::INFINITY,
            ..Default::default()
        },
        Compaction {
            retain_ratio: Some(0.4),
            retain_tokens: Some(0),
            ..Default::default()
        },
        Compaction {
            threshold_ratio: 0.2,
            ..Default::default()
        },
        Compaction {
            summarization_model: Some("m".into()),
            ..Default::default()
        },
        Compaction {
            summary_timeout: Some(Duration::ZERO),
            ..Default::default()
        },
        Compaction {
            max_summary_stream_events: 0,
            ..Default::default()
        },
    ] {
        assert!(matches!(
            configured()?.compaction(Some(policy)).open(),
            Err(Error::Config { .. })
        ));
    }
    assert!(matches!(helper().context_window(0).build(), Err(Error::Config { .. })));
    Ok(())
}

#[tokio::test]
async fn summary_admission_counts_instructions_and_replay_together() -> Test {
    let policy = Compaction {
        max_summary_request_bytes: 20_000,
        auto: false,
        ..Default::default()
    };
    let mut session = helper()
        .instructions("instructions ".repeat(2000))
        .build()?
        .session()
        .compaction(Some(policy))
        .model_provider("mock", |request: ModelRequest| {
            assert!(request.max_tokens.is_none());
            futures_util::stream::iter(answer().into_iter().map(Ok))
        })
        .open()?;
    for _ in 0..4 {
        session.run("detail ".repeat(400)).await?;
    }
    let result = session.compact(Duration::from_secs(1)).await;
    assert!(matches!(result, Err(Error::Model {code, ..}) if code == "MODEL_REQUEST_TOO_LARGE"));
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn runtime_override_uses_the_shorter_configured_summary_timeout() -> Test {
    let runtime = ai_agent_sdk::runtime::Runtime::builder()
        .model_provider("mock", |_| futures_util::stream::iter(answer().into_iter().map(Ok)))
        .model_provider("slow", |_| futures_util::stream::pending())
        .build()?;
    let duration = Duration::from_millis(5);
    let agent = helper().compaction(None).build()?;
    let mut session = runtime
        .session(&agent)
        .compaction(Some(Compaction {
            summary_timeout: Some(duration),
            summarization_provider: Some("slow".into()),
            summarization_model: Some("abridge".into()),
            ..Default::default()
        }))
        .open()?;
    for _ in 0..4 {
        session.run("detail ".repeat(400)).await?;
    }
    let start = tokio::time::Instant::now();
    assert!(session.compact(Duration::from_secs(2)).await.is_err());
    assert_eq!(start.elapsed(), duration);
    session.run("again").await?;
    runtime.close(duration).await;
    Ok(())
}
