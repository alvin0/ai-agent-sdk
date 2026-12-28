//! Model stream admission and deadlines over opaque host-owned chunks.

use crate::{
    io::{
        AbortSignal, Host, Value,
        bridge::{BridgeTask, SyncEffects, callback_error},
    },
    protocol::Admission,
    provider_http::race,
};
use serde::Deserialize;
use serde_json::json;
use std::{cell::Cell, future::pending};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    model_timeout_ms: Option<f64>,
    model_idle_timeout_ms: f64,
    max_request_bytes: f64,
    max_response_bytes: f64,
    max_stream_events: Option<f64>,
    teardown_timeout_ms: f64,
}

struct Stream<'a, H> {
    host: &'a H,
    caller: &'a AbortSignal,
    effects: AbortSignal,
    expired: Cell<Option<&'static str>>,
    limits: Limits,
}

impl<H: Host> Stream<'_, H> {
    async fn call(&self, name: &str, value: Value) -> Result<Value, Value> {
        self.host.call(name, value, &self.effects).await.map_err(callback_error)
    }

    async fn abort(&self, message: &str) -> Result<(), Value> {
        self.call("abortStream", json!(message)).await.map(|_| ())
    }

    async fn fail(&self, code: &str, message: String) -> Result<(), Value> {
        let kind = if code == "ABORTED" { "aborted" } else { "error" };
        self.call(
            "finishChunk",
            json!({ "kind": kind, "failure": { "code": code, "message": message } }),
        )
        .await
        .map(|_| ())
    }

    async fn request_admitted(&self) -> Result<bool, Value> {
        let reply = self.call("requestSize", Value::Null).await?;
        if let Some(error) = reply.get("error").and_then(Value::as_str) {
            self.fail(
                "INVALID_MODEL_REQUEST",
                format!("model request is not serializable: {error}"),
            )
            .await?;
            return Ok(false);
        }
        if reply
            .as_f64()
            .is_some_and(|bytes| bytes > self.limits.max_request_bytes)
        {
            self.fail(
                "MODEL_REQUEST_TOO_LARGE",
                format!("model request exceeds the {}-byte limit", self.limits.max_request_bytes),
            )
            .await?;
            return Ok(false);
        }
        Ok(true)
    }

    async fn expire(&self, reason: &'static str) -> Result<bool, Value> {
        if self.expired.get().is_none() {
            self.expired.set(Some(reason));
            self.abort(&self.timeout_message(reason)).await?;
        }
        pending().await
    }

    async fn wait(&self, delay: f64) -> Result<(), Value> {
        self.host
            .sleep(timer_delay(delay), &self.effects)
            .await
            .map_err(callback_error)
    }

    async fn idle(&self) -> Result<bool, Value> {
        let mut delay = self.limits.model_idle_timeout_ms;
        loop {
            self.wait(delay.ceil()).await?;
            let elapsed = self
                .call("idleElapsed", Value::Null)
                .await?
                .as_f64()
                .unwrap_or_default();
            delay = self.limits.model_idle_timeout_ms - elapsed;
            if delay <= 0.0 {
                return self.expire("idle").await;
            }
        }
    }

    async fn total(&self) -> Result<bool, Value> {
        if let Some(duration) = self.limits.model_timeout_ms {
            self.wait(duration).await?;
            return self.expire("total").await;
        }
        pending().await
    }

    fn timeout_message(&self, reason: &str) -> String {
        if reason == "total" {
            format!(
                "model stream exceeded {}ms",
                self.limits.model_timeout_ms.unwrap_or_default()
            )
        } else {
            format!("model stream sent no data for {}ms", self.limits.model_idle_timeout_ms)
        }
    }

    async fn pump(&self) -> Result<bool, Value> {
        let output = self
            .call(
                "pumpStream",
                json!({
                    "maxEvents": self.limits.max_stream_events, "maxBytes": self.limits.max_response_bytes,
                }),
            )
            .await?;
        if output.is_null() {
            return Ok(true);
        }
        if output.get("interrupted").is_some() {
            let (code, message) = if self.caller.is_aborted() {
                let reason = self.call("abortMessage", Value::Null).await?;
                ("ABORTED", reason.as_str().unwrap_or_default().to_owned())
            } else if let Some(expired) = self.expired.get() {
                ("MODEL_TIMEOUT", self.timeout_message(expired))
            } else {
                (
                    "MODEL_STREAM_ABORTED",
                    output
                        .get("interrupted")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                )
            };
            self.fail(code, message).await?;
            return Ok(false);
        }
        let (code, message, abort) = if let Some(message) = output.get("invalid").and_then(Value::as_str) {
            (
                "INVALID_MODEL_STREAM",
                format!("model adapter emitted an invalid stream chunk: {message}"),
                "invalid model stream chunk",
            )
        } else if let Some(message) = output.get("unserializable").and_then(Value::as_str) {
            (
                "INVALID_MODEL_STREAM",
                format!("model adapter emitted a non-serializable stream chunk: {message}"),
                "non-serializable model stream chunk",
            )
        } else {
            match output.get("rejection").and_then(Value::as_u64) {
                Some(2) => self.resource_failure(Admission::EventLimit),
                Some(3) => self.resource_failure(Admission::ByteLimit),
                Some(4) => (
                    "INVALID_MODEL_STREAM",
                    "model adapter emitted data after its terminal finish chunk".into(),
                    "invalid model stream",
                ),
                _ => return Err(json!({ "message": "Invalid stream pump result" })),
            }
        };
        self.fail(code, message).await?;
        self.abort(abort).await?;
        Ok(false)
    }

    fn resource_failure(&self, limit: Admission) -> (&'static str, String, &'static str) {
        let dimension = if limit == Admission::EventLimit {
            format!("{}-event", self.limits.max_stream_events.unwrap_or(f64::INFINITY))
        } else {
            format!("{}-byte", self.limits.max_response_bytes)
        };
        (
            "MODEL_RESPONSE_TOO_LARGE",
            format!("model response exceeds the {dimension} limit"),
            "model response resource limit exceeded",
        )
    }

    async fn consume(&self) -> Result<bool, Value> {
        match race(race(self.total(), self.idle()), self.pump()).await {
            Ok(Ok(result) | Err(result)) | Err(result) => result,
        }
    }

    async fn teardown(&self) -> Result<bool, Value> {
        self.abort("model stream closed before exhaustion").await?;
        let closing = self.call("closeStream", Value::Null);
        let duration = self.limits.teardown_timeout_ms;
        // The host's legacy settlement timer observes the web timer overflow behavior.
        match race(closing, self.host.sleep(timer_delay(duration), &self.effects)).await {
            Ok(reply) => reply.map(|_| true),
            Err(result) => {
                result.map_err(callback_error)?;
                self.fail(
                    "MODEL_TEARDOWN_TIMEOUT",
                    format!(
                        "model stream ignored cancellation for more than {duration}ms; \
                         the adapter operation may still be running"
                    ),
                )
                .await?;
                Ok(false)
            }
        }
    }
}

fn timer_delay(duration: f64) -> u64 {
    if duration > 2_147_483_647.0 {
        return 1;
    }
    std::time::Duration::try_from_secs_f64(duration.max(1.0) / 1_000.0)
        .ok()
        .and_then(|value| u64::try_from(value.as_millis()).ok())
        .unwrap_or(1)
}

pub async fn run(host: &impl Host, signal: &AbortSignal, limits: Limits) -> Result<Value, Value> {
    let stream = Stream {
        host,
        caller: signal,
        effects: AbortSignal::default(),
        expired: Cell::new(None),
        limits,
    };
    if !stream.request_admitted().await? {
        return Ok(Value::Null);
    }
    stream.call("openStream", Value::Null).await?;
    let finished = stream.consume().await;
    let settled = if matches!(finished, Ok(true)) {
        true
    } else {
        stream.teardown().await?
    };
    finished?;
    stream.call("recordReport", json!(settled)).await
}

pub fn task(input: &str, sync: SyncEffects) -> serde_json::Result<BridgeTask> {
    let input: Value = crate::js_json_utf16::from_host(input)?;
    match input.get("operation").and_then(Value::as_str) {
        Some("round") => Ok(BridgeTask::new(sync, |host, signal| async move {
            super::round::run(&host, &signal).await
        })),
        Some("force-final" | "structured-final" | "retry-final") => {
            Ok(BridgeTask::new(sync, |host, signal| async move {
                let operation = input.get("operation").and_then(Value::as_str).unwrap_or_default();
                super::final_round::run(&host, &signal, operation).await
            }))
        }
        _ => {
            let limits = serde_json::from_value(input)?;
            Ok(
                BridgeTask::new(sync, |host, signal| async move { run(&host, &signal, limits).await })
                    .with_js_utf16(true),
            )
        }
    }
}
