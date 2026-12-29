use crate::{accounting::UsageCounters, io::Host};
use serde_json::{Value, json};

use super::Session;

pub(super) fn account(session: &mut Session<'_, impl Host>, mut chunk: Value) -> Option<Value> {
    let progress = match chunk.get("type").and_then(Value::as_str) {
        Some("usage-progress") => true,
        Some("usage") => false,
        _ => return Some(chunk),
    };
    let usage = chunk.get("usage").unwrap_or(&Value::Null);
    session.evidence.reported = Some(usage.clone());
    session.evidence.usage_final = progress.then_some(false);
    let read = |key| usage.get(key).map(|value| value.as_f64().unwrap_or(f64::NAN));
    let validation = UsageCounters {
        input_tokens: read("inputTokens"),
        output_tokens: read("outputTokens"),
        total_tokens: read("totalTokens"),
        cache_read_tokens: read("cacheReadTokens"),
        cache_write_tokens: read("cacheWriteTokens"),
        reasoning_tokens: read("reasoningTokens"),
    }
    .validate(true);
    session.attempts.observe(validation, progress);
    if !progress && !validation.complete {
        return None;
    }
    let counters = validation.counters;
    let reported = [
        ("inputTokens", counters.input_tokens),
        ("outputTokens", counters.output_tokens),
        ("totalTokens", counters.total_tokens),
        ("cacheReadTokens", counters.cache_read_tokens),
        ("cacheWriteTokens", counters.cache_write_tokens),
        ("reasoningTokens", counters.reasoning_tokens),
    ]
    .into_iter()
    .filter_map(|(key, value)| value.map(|value| (key.into(), json!(value))))
    .collect::<serde_json::Map<_, _>>();
    if reported.is_empty() {
        return None;
    }
    crate::provider_http::put(&mut chunk, "usage", Value::Object(reported));
    if progress && let Some(id) = &session.attempt_id {
        crate::provider_http::put(&mut chunk, "attemptId", json!(id));
    }
    Some(chunk)
}
