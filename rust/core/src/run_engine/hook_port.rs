//! A continuation can still run after the scheduler has retired its ticket.
//! The host binds the live methods at that point, including newly added ones.
mod application;
pub(crate) mod broker;
use serde_json::{Value, json};

pub(crate) const SPAN_FIELDS: [&str; 11] = [
    "traceId",
    "spanId",
    "parentSpanId",
    "runId",
    "conversationId",
    "sessionId",
    "turnId",
    "modelCallId",
    "attemptId",
    "toolCallId",
    "providerRequestId",
];

pub(crate) fn span_fields(input: &Value) -> Value {
    let Some(values) = input.as_array().filter(|v| v.len() == SPAN_FIELDS.len()) else {
        return Value::Null;
    };
    let mut fields = serde_json::Map::new();
    for (key, value) in SPAN_FIELDS.into_iter().zip(values) {
        match key {
            "traceId" | "spanId" | "runId" if value.is_string() => {}
            "traceId" | "spanId" | "runId" => return Value::Null,
            "parentSpanId" if value.is_null() || value.is_string() => {}
            _ if value.is_null() => continue,
            _ if value.as_str().is_some_and(|s| !s.is_empty()) => {}
            _ => return Value::Null,
        }
        fields.insert(key.to_owned(), value.clone());
    }
    Value::Object(fields)
}

pub(crate) fn detached(input: &Value) -> Value {
    let after = input.get("after").and_then(Value::as_u64).unwrap_or_default();
    let slots = input.get("before").and_then(Value::as_array);
    let next = slots
        .into_iter()
        .flatten()
        .zip(0_u64..)
        .find(|(present, index)| *index > after && present.as_bool() == Some(true));
    match next {
        Some((_, index)) => json!({"policy":index}),
        None => json!({"value":super::authorization::Before::Allow}),
    }
}

/// A lifecycle stop takes precedence over simultaneous cancellation. Poll the
/// signal only if the previous handler left the lifecycle running.
#[cfg(any(feature = "js-glue", test))]
pub(crate) fn check_running<T, E>(
    stopped: bool,
    stop: impl FnOnce() -> Result<T, E>,
    check_signal: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    if stopped { stop() } else { check_signal() }
}

/// Only the host can evaluate its regular expressions. The selection and
/// lifetime of each handler use the same planner as a team hook.
pub(crate) fn launch(input: &Value) -> Value {
    crate::team::host_receipts::launch(input, &mut |_, _| Ok(input.get("matches").cloned().unwrap_or_default()))
        .unwrap_or_else(|error| json!({"error":error.message}))
}

pub(crate) fn teardown_wait<T: From<u32> + PartialOrd>(ms: T) -> T {
    if ms > T::from(2_147_483_647) { T::from(1) } else { ms }
}

pub(crate) fn expiry(name: &str, timeout: u64, teardown: u64, settled: bool) -> (&'static str, String) {
    if matches!(failure(settled, false), Failure::Timeout) {
        ("HOOK_TIMEOUT", format!("turn hook '{name}' exceeded {timeout}ms"))
    } else {
        (
            "HOOK_TEARDOWN_TIMEOUT",
            format!("turn hook '{name}' ignored cancellation for more than {teardown}ms"),
        )
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum Failure {
    Teardown,
    Abort,
    Timeout,
}

fn failure(settled: bool, parent: bool) -> Failure {
    match (settled, parent) {
        (false, _) => Failure::Teardown,
        (_, true) => Failure::Abort,
        _ => Failure::Timeout,
    }
}

/// The callback, abort and timer can race in one host reaction.
pub(crate) fn deadline(input: &Value) -> Value {
    let yes = |k: &str| input.get(k).and_then(Value::as_bool) == Some(true);
    if input.get("settled").is_some() {
        return json!(failure(yes("settled"), yes("parent")));
    }
    if yes("cancelled") || yes("aborted") {
        let limit = input.get("teardownMs").and_then(Value::as_f64).unwrap_or_default();
        // A host timer reads a longer delay as an immediate one.
        return json!({"wait":teardown_wait(limit)});
    }
    if yes("rejected") {
        json!("throw")
    } else {
        json!("return")
    }
}

/// A wakeup and the work can become ready in the same reaction.
/// The host compares reasons by identity, including for a linked parent signal.
pub(crate) fn pipeline(input: &Value) -> Value {
    let yes = |key: &str| input.get(key).and_then(Value::as_bool) == Some(true);
    let expired = yes("own") || yes("wake");
    match input.get("op").and_then(Value::as_str) {
        Some("finish") if yes("settled") => json!("expired"),
        Some("finish") if yes("body") => json!("body"),
        Some("finish") => json!("stage"),
        Some("race") if expired => json!("wait"),
        Some("race") if yes("rejected") => json!("throw"),
        Some("race") => json!("return"),
        Some("wave") => json!(super::host_plan::lifetimes::tool_wave([yes("settled"), yes("review")])),
        Some("read") if expired => json!("expire"),
        Some("read") => json!("invoke"),
        Some("arm") if !yes("parent") => crate::tool::policy("expiryReason", input),
        _ => Value::Null,
    }
}

pub(crate) fn retry(input: &Value) -> Value {
    if input.as_str() == Some("retry") {
        json!("retry")
    } else {
        json!("fail")
    }
}

/// A turn which has already stopped can still report a missed teardown.
pub(crate) fn interrupted(input: &Value) -> Value {
    let text = |key: &str| input.get(key).and_then(Value::as_str);
    let failure = text("reply") == Some("failure");
    let report = failure && text("effect") != Some("requestError") && text("code") == Some("HOOK_TEARDOWN_TIMEOUT");
    let threw = failure && input.get("reached").and_then(Value::as_bool) != Some(true);
    json!({"report":report,"threw":threw,"returned":text("reply")==Some("stepDecision")})
}

/// A getter on a decision can give a different answer on the second read.
/// Never ask for fields of a verdict which the turn will ignore.
pub(crate) fn read(input: &Value) -> Value {
    let word = input.get("word").and_then(Value::as_str);
    match input.get("at").and_then(Value::as_str) {
        Some("session") if word != Some("reject") => json!({"fields":["messages","prepend"]}),
        Some("step") if word == Some("reject") => json!({"fields":["reason"],"kind":"reject"}),
        Some("step") if input.get("copied").and_then(Value::as_bool) == Some(true) => json!({"reuse":true}),
        Some("step") => json!({"fields":["messages","prepend"]}),
        Some("turn") if word == Some("yield") => json!({"kind":"yield"}),
        Some("turn") if input.get("extend").and_then(Value::as_bool) == Some(true) => json!({"again":true}),
        Some("extension") if word == Some("continue") => json!({"kind":"continue","fields":["messages"]}),
        _ => json!({}),
    }
}

#[cfg(test)]
mod tests;

/// Fallback cancellation window in milliseconds.
pub(crate) const TEARDOWN_MS: u32 = 30_000;
