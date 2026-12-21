//! Drive a compaction model call while the host retains its request and stream objects.
use crate::{
    io::{AbortSignal, Host, bridge::callback_error},
    protocol::{Admission, ChunkKind, StreamAdmission},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{future::poll_fn, pin::pin, task::Poll};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryLimits {
    max_summary_tokens: f64,
    max_summary_request_bytes: f64,
    max_summary_stream_events: f64,
    max_summary_response_bytes: f64,
    teardown_timeout_ms: u64,
}

pub async fn run(host: &impl Host, limits: SummaryLimits, signal: &AbortSignal) -> Result<Value, Value> {
    check_usage_admission(host, signal).await?;
    let info = effect(host, "summary.resolveModel", Value::Null, signal).await?;
    let output = info.get("maxOutputTokens").and_then(Value::as_f64).unwrap_or(f64::MAX);
    let context = info
        .get("contextWindow")
        .and_then(Value::as_f64)
        .map_or(f64::MAX, |value| (value - 1.0).max(1.0));
    let tokens = limits.max_summary_tokens.min(output).min(context);
    let bytes = effect(host, "summary.prepareRequest", json!(tokens), signal).await?;
    if bytes
        .as_f64()
        .is_some_and(|bytes| bytes > limits.max_summary_request_bytes)
    {
        return Err(coded(
            "MODEL_REQUEST_TOO_LARGE",
            format!(
                "compaction summary request exceeds the {}-byte limit",
                limits.max_summary_request_bytes
            ),
        ));
    }
    check_usage_admission(host, signal).await?;
    effect(host, "summary.open", Value::Null, signal).await?;
    let mut failure = collect(host, &limits, signal).await.err();
    let cleanup = AbortSignal::default();
    if failure.is_some() && !close(host, limits.teardown_timeout_ms, &cleanup).await {
        failure = Some(coded(
            "MODEL_TEARDOWN_TIMEOUT",
            format!(
                "compaction model stream ignored cancellation for more than {}ms",
                limits.teardown_timeout_ms
            ),
        ));
    }
    let accounting = effect(host, "summary.account", Value::Null, &cleanup).await;
    if let Some(error) = failure {
        return Err(error);
    }
    check_accounting(accounting?)?;
    let result = effect(host, "summary.result", Value::Null, &cleanup).await?;
    finish(result)
}

async fn effect(host: &impl Host, name: &str, payload: Value, signal: &AbortSignal) -> Result<Value, Value> {
    signal
        .race(host.call(name, payload, signal))
        .await
        .map_err(callback_error)
}

async fn check_usage_admission(host: &impl Host, signal: &AbortSignal) -> Result<(), Value> {
    let stop = effect(host, "summary.usageStop", Value::Null, signal).await?;
    if stop.is_null() {
        return Ok(());
    }
    let code = if stop.as_bool() == Some(true) {
        "USAGE_REQUIRED"
    } else {
        "USAGE_UNAVAILABLE"
    };
    Err(coded(code, "compaction cannot dispatch after a mandatory usage stop"))
}

fn check_accounting(decision: Value) -> Result<(), Value> {
    if decision.get("usageRequired").and_then(Value::as_bool) == Some(true) {
        return Err(coded(
            "USAGE_REQUIRED",
            "compaction model usage is required by the configured run policy",
        ));
    }
    if decision.get("usageUnavailable").and_then(Value::as_bool) == Some(true) {
        return Err(coded(
            "USAGE_UNAVAILABLE",
            "compaction model usage is unavailable for the configured budget",
        ));
    }
    Ok(())
}

async fn collect(host: &impl Host, limits: &SummaryLimits, signal: &AbortSignal) -> Result<(), Value> {
    let mut admission = StreamAdmission::new(limits.max_summary_stream_events, limits.max_summary_response_bytes);
    loop {
        let chunk = effect(host, "summary.next", Value::Null, signal).await?;
        let Some(bytes) = chunk.as_f64() else { return Ok(()) };
        match admission.check(bytes) {
            Admission::Publish => {}
            Admission::EventLimit | Admission::ByteLimit => {
                return Err(coded(
                    "MODEL_RESPONSE_TOO_LARGE",
                    "compaction summary response exceeded its resource limit",
                ));
            }
            Admission::AfterFinish => {
                return Err(coded(
                    "INVALID_MODEL_STREAM",
                    "compaction summarizer emitted data after its terminal finish chunk",
                ));
            }
            other => {
                return Err(error(format!(
                    "unknown compaction stream admission decision {}",
                    other as u32
                )));
            }
        }
        let terminal = effect(host, "summary.push", Value::Null, signal).await?;
        if terminal.as_bool() == Some(true) {
            admission.observe(ChunkKind::Finish, None);
        }
    }
}

async fn close(host: &impl Host, ms: u64, signal: &AbortSignal) -> bool {
    let mut closing = pin!(host.call("summary.close", Value::Null, signal));
    let mut timeout = pin!(host.sleep(ms, signal));
    poll_fn(|ctx| {
        if closing.as_mut().poll(ctx).is_ready() {
            return Poll::Ready(true);
        }
        match timeout.as_mut().poll(ctx) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(_) => Poll::Ready(false),
        }
    })
    .await
}

fn finish(result: Value) -> Result<Value, Value> {
    let kind = result.get("kind").and_then(Value::as_str);
    match kind {
        Some("aborted" | "error") => {
            let failure = result.get("failure").unwrap_or(&Value::Null);
            return Err(json!({
                "name": "Error", "message": failure.get("message"), "code": failure.get("code"),
            }));
        }
        Some("max-tokens") => return Err(error("compaction summary was truncated at maxSummaryTokens")),
        Some("tool-calls") => return Err(error("compaction summarizer attempted a tool call")),
        _ => {}
    }
    let text = result
        .get("text")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    let summary =
        text.trim_matches(|ch: char| u16::try_from(u32::from(ch)).is_ok_and(crate::js_text::is_js_whitespace));
    if summary.is_empty() {
        return Err(error("compaction summarizer produced no text"));
    }
    Ok(json!(summary))
}

fn error(message: impl Into<String>) -> Value {
    json!({ "name": "Error", "message": message.into() })
}

fn coded(code: &str, message: impl Into<String>) -> Value {
    json!({ "name": "Error", "code": code, "message": message.into() })
}
