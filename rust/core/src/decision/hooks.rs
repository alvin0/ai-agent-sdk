//! Admission and completion of a physical decision attempt.
use super::{Outcome, host_failure};
use crate::io::{AbortSignal, Host};
use serde_json::{Value, json};
use std::cell::RefCell;

#[derive(Default)]
pub(super) struct Evidence {
    pub(super) start: Value,
    pub(super) end: Value,
}

#[derive(Clone, Copy)]
pub(super) struct Native<'a> {
    pub(super) token: &'a str,
    pub(super) traceparent: Option<&'a str>,
    pub(super) origin: &'a str,
    pub(super) evidence: &'a RefCell<Evidence>,
}

#[derive(Clone, Copy)]
pub(super) enum Hooks<'a> {
    Binding,
    Application(Native<'a>),
}

impl Hooks<'_> {
    pub(super) async fn start(
        self,
        host: &impl Host,
        signal: &AbortSignal,
        mut facts: Value,
    ) -> Result<(Value, Value), Value> {
        let Self::Application(native) = self else {
            let credential = host
                .call("credential", Value::Null, signal)
                .await
                .map_err(host_failure)?;
            let head = host.call("startAttempt", facts, signal).await.map_err(host_failure)?;
            return Ok((credential, head));
        };
        super::put(&mut facts, "origin", json!(native.origin));
        native.evidence.borrow_mut().start = facts;
        let head = native
            .traceparent
            .map_or_else(|| json!({}), |value| json!({"traceparent":value}));
        Ok((json!(native.token), head))
    }

    pub(super) async fn end(self, host: &impl Host, record: Value) -> Outcome {
        match self {
            Self::Application(native) => {
                native.evidence.borrow_mut().end = record;
                Ok(Value::Null)
            }
            Self::Binding => host
                .call("endAttempt", record, &AbortSignal::default())
                .await
                .map_err(host_failure),
        }
    }

    pub(super) async fn retry_after(self, host: &impl Host, signal: &AbortSignal, raw: String) -> Outcome {
        match self {
            Self::Binding => host.call("retryAfter", json!(raw), signal).await.map_err(host_failure),
            Self::Application(_) => {
                let delay = raw.trim().parse::<f64>().ok().and_then(seconds_delay).or_else(|| {
                    let date = crate::provider_http::call::http_date_ms(&raw)?;
                    Some(date_delay(date.to_string().parse::<f64>().ok()?, host.now_ms()))
                });
                Ok(json!(delay))
            }
        }
    }
}

pub(crate) fn seconds_delay(seconds: f64) -> Option<f64> {
    seconds.is_finite().then_some(seconds * 1000.0)
}

pub(crate) fn date_delay(parsed: f64, now: f64) -> f64 {
    parsed - now
}
