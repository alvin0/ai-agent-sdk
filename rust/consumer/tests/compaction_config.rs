//! Public, session-independent policy resolution against the binding's defaults and diagnostics.
use ai_agent_sdk::{Compaction, Error, resolve_compaction_config};
use serde_json::{Value, json};
use std::time::Duration;

fn render(policy: Compaction) -> Value {
    let mut result = json!({
        "auto":policy.auto, "maxInputTokens":policy.max_input_tokens, "thresholdRatio":policy.threshold_ratio,
        "retainRatio":policy.retain_ratio, "retainTokens":policy.retain_tokens,
        "summarizationProvider":policy.summarization_provider,"summarizationModel":policy.summarization_model,
        "summarizationEffort":policy.summarization_effort,"maxSummaryTokens":policy.max_summary_tokens,
        "compactionRetries":policy.compaction_retries,"maxOverflowRetries":policy.max_overflow_retries,
        "maxSummaryInputChars":policy.max_summary_input_chars,"maxSummaryRequestChars":policy.max_summary_request_chars,
        "maxSummaryRequestBytes":policy.max_summary_request_bytes,
        "maxSummaryResponseBytes":policy.max_summary_response_bytes,
        "maxSummaryStreamEvents":policy.max_summary_stream_events,"maxToolResultChars":policy.max_tool_result_chars,
        "summaryTimeoutMs":policy.summary_timeout.map(|time|time.as_millis()),
        "teardownTimeoutMs":policy.teardown_timeout.as_millis(),
    });
    if let Some(object) = result.as_object_mut() {
        object.retain(|_, item| !item.is_null());
    }
    result
}

fn settings() -> Vec<Compaction> {
    vec![
        Compaction::default(),
        Compaction {
            auto: false,
            retain_tokens: Some(0),
            threshold_ratio: 0.1,
            max_input_tokens: Some(512),
            compaction_retries: 0,
            max_overflow_retries: 0,
            ..Compaction::default()
        },
        Compaction {
            retain_ratio: Some(0.3),
            threshold_ratio: 0.7,
            summarization_model: Some(" custom ".into()),
            summarization_provider: Some("local".into()),
            summarization_effort: Some("medium".into()),
            max_summary_tokens: 9,
            max_summary_request_chars: 10,
            max_summary_input_chars: 11,
            max_summary_request_bytes: 12,
            max_summary_response_bytes: 13,
            max_summary_stream_events: 14,
            max_tool_result_chars: 15,
            teardown_timeout: Duration::from_millis(16),
            summary_timeout: Some(Duration::from_millis(17)),
            ..Compaction::default()
        },
    ]
}

fn invalid() -> Vec<Compaction> {
    let base = Compaction::default();
    vec![
        Compaction {
            retain_ratio: Some(0.2),
            retain_tokens: Some(0),
            ..base.clone()
        },
        Compaction {
            summarization_model: Some("only".into()),
            ..base.clone()
        },
        Compaction {
            threshold_ratio: 1.0,
            ..base.clone()
        },
        Compaction {
            retain_ratio: Some(0.0),
            ..base.clone()
        },
        Compaction {
            threshold_ratio: 0.2,
            ..base.clone()
        },
        Compaction {
            max_input_tokens: Some(0),
            ..base.clone()
        },
        Compaction {
            summarization_provider: Some(" ".into()),
            summarization_model: Some("m".into()),
            ..base.clone()
        },
        Compaction {
            summarization_effort: Some(String::new()),
            ..base.clone()
        },
    ]
}

fn invalid_limits() -> Vec<Compaction> {
    let base = Compaction::default();
    vec![
        Compaction {
            max_summary_tokens: 0,
            ..base.clone()
        },
        Compaction {
            max_summary_request_chars: 0,
            ..base.clone()
        },
        Compaction {
            max_summary_input_chars: 0,
            ..base.clone()
        },
        Compaction {
            max_summary_request_bytes: 0,
            ..base.clone()
        },
        Compaction {
            max_summary_response_bytes: 0,
            ..base.clone()
        },
        Compaction {
            max_summary_stream_events: 0,
            ..base.clone()
        },
        Compaction {
            summary_timeout: Some(Duration::ZERO),
            ..base.clone()
        },
        Compaction {
            teardown_timeout: Duration::ZERO,
            ..base.clone()
        },
        Compaction {
            max_tool_result_chars: 0,
            ..base
        },
    ]
}

#[test]
fn resolve_defaults_overrides_and_errors_without_a_session() -> Result<(), Box<dyn std::error::Error>> {
    let expected: Vec<Value> = serde_json::from_str(include_str!("compaction_config.json"))?;
    let mut results = Vec::new();
    for policy in settings() {
        let config = resolve_compaction_config(policy)?;
        results.push(render(config));
    }
    for policy in invalid().into_iter().chain(invalid_limits()) {
        let Err(Error::Config { message }) = resolve_compaction_config(policy) else {
            return Err("expected configuration error".into());
        };
        results.push(Value::String(message));
    }
    assert_eq!(results, expected);
    Ok(())
}
