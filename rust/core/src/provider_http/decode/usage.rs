use crate::{accounting::UsageCounters, io::Host};
use serde_json::{Value, json};

use super::Session;

pub(super) fn plain_output(chunk: &Value) -> bool {
    !matches!(
        chunk.get("type").and_then(Value::as_str),
        Some("usage" | "usage-progress" | "finish")
    )
}

// Physical billing covers the whole decoded packet, even if a terminal
// receipt retires some rows before the consumer requests another batch.
// Live attempt callbacks, by contrast, observe only rows reached on demand.
pub(super) fn prepare(session: &mut Session<'_, impl Host>, mut rows: Vec<Value>) -> Vec<Value> {
    if session.portable {
        rows.retain_mut(|row| normalize(session, row));
    }
    rows
}

pub(super) fn account(session: &mut Session<'_, impl Host>, mut chunk: Value) -> Option<Value> {
    (session.portable || normalize(session, &mut chunk)).then_some(chunk)
}

fn normalize(session: &mut Session<'_, impl Host>, chunk: &mut Value) -> bool {
    let progress = match chunk.get("type").and_then(Value::as_str) {
        Some("usage-progress") => true,
        Some("usage") => false,
        _ => return true,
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
        return false;
    }
    let counters = validation.counters;
    // After validation every present counter is a nonnegative safe integer.
    // Expose that representation to Rust protocol observers while keeping
    // the original provider report in the attempt evidence above.
    let report = |value| {
        if session.portable {
            Value::from(crate::composition::observation_counter(value, 0.0))
        } else {
            json!(value)
        }
    };
    let reported = [
        ("inputTokens", counters.input_tokens),
        ("outputTokens", counters.output_tokens),
        ("totalTokens", counters.total_tokens),
        ("cacheReadTokens", counters.cache_read_tokens),
        ("cacheWriteTokens", counters.cache_write_tokens),
        ("reasoningTokens", counters.reasoning_tokens),
    ]
    .into_iter()
    .filter_map(|(key, value)| value.map(|value| (key.into(), report(value))))
    .collect::<serde_json::Map<_, _>>();
    if reported.is_empty() {
        return false;
    }
    crate::provider_http::put(chunk, "usage", Value::Object(reported));
    if progress && let Some(id) = &session.attempt_id {
        crate::provider_http::put(chunk, "attemptId", json!(id));
    }
    true
}
