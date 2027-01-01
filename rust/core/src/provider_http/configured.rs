//! Compatibility for hosts that dispatch the named HTTP operations.
use super::{
    discovery::{self, History, Port, Publication, Read, Route, Settlement, Timing},
    policy::{Fault, Host as PolicyHost},
};
use crate::io::{AbortSignal, Host, HostError};
use serde_json::{Value, json};

pub(super) async fn connect(host: &impl Host, signal: &AbortSignal, input: &Value) -> Result<Value, HostError> {
    let auth = super::auxiliary::resolve_auth(host, signal, input).await?;
    let static_models = host.call("mergeAuth", auth, signal).await?;
    if static_models != Value::Bool(true) {
        host.call("models", Value::Null, signal).await?;
    }
    Ok(Value::Null)
}

pub(super) async fn catalog(host: &impl Host, signal: &AbortSignal) -> Result<Value, HostError> {
    discovery::resolve(Adapter { host, signal }).await.map(|()| Value::Null)
}

struct Adapter<'a, H> {
    host: &'a H,
    signal: &'a AbortSignal,
}

fn invalid() -> HostError {
    HostError::Other("Invalid HTTP catalog admission".into())
}

impl<H: Host> Adapter<'_, H> {
    async fn effect(&self, key: &str) -> Result<Value, HostError> {
        self.signal.race(self.host.call(key, Value::Null, self.signal)).await
    }
}

impl<H: Host> Port for Adapter<'_, H> {
    type Models = ();
    type Wait = ();
    type Lease = ();
    type Error = HostError;
    async fn admit(&self) -> Result<Read<(), (), ()>, HostError> {
        match self.effect("admit").await?.as_str() {
            Some("ready") => Ok(Read::Ready(())),
            Some("follow") => Ok(Read::Follow(())),
            Some("lead") => Ok(Read::Lead(())),
            _ => Err(invalid()),
        }
    }
    async fn follow(&self, (): ()) -> Result<Option<()>, HostError> {
        Ok((self.effect("follow").await? == true).then_some(()))
    }
    async fn load(&self, _: &()) -> Result<Option<()>, HostError> {
        match self.effect("discover").await {
            Ok(_) => Ok(Some(())),
            Err(error @ HostError::Aborted(_)) => Err(error),
            Err(_) => Ok(None),
        }
    }
    async fn publish(&self, (): (), result: Publication<()>) -> Result<(), HostError> {
        self.host
            .call("finish", json!(result.name()), &AbortSignal::default())
            .await?;
        Ok(())
    }
}

impl<T> Publication<T> {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Found(_) => "success",
            Self::Failed => "failed",
            Self::Aborted => "aborted",
        }
    }
}

/// Without discovery a missing fixed catalog yields a fresh empty result.
pub(super) fn empty_catalog(discovery: bool) -> bool {
    !discovery
}

fn facts(state: &Value) -> (History, Timing, f64) {
    let number = |key| state.get(key).and_then(Value::as_f64);
    let history = History {
        fetched: number("fetchedAt"),
        failed: number("failedAt"),
    };
    let defaults = Timing::from(discovery::CatalogPolicy::default());
    let timing = Timing {
        ttl: number("ttl").unwrap_or(defaults.ttl),
        stale: number("staleTtl").unwrap_or(defaults.stale),
        backoff: number("backoff").unwrap_or(defaults.backoff),
    };
    (history, timing, number("now").unwrap_or(f64::NAN))
}

pub(super) fn admit_catalog(state: &Value, host: &mut PolicyHost<'_>) -> Result<Value, Fault> {
    let (history, timing, now) = facts(state);
    let route = if empty_catalog(state.get("enabled") != Some(&Value::Bool(false))) {
        Route::Empty
    } else {
        history.admit(&timing, now, state.get("inflight") == Some(&Value::Bool(true)))
    };
    let (effect, reply) = match route {
        Route::Cached => ("cached", "ready"),
        Route::Empty => ("empty", "ready"),
        Route::Follow => ("follow", "follow"),
        Route::Lead => ("lead", "lead"),
    };
    host.call(effect, Value::Null)?;
    Ok(json!(reply))
}

pub(super) fn finish_catalog(input: &Value, host: &mut PolicyHost<'_>) -> Result<Value, Fault> {
    let state = input.get(1).unwrap_or(&Value::Null);
    let stamp = state.get("now").cloned().unwrap_or_default();
    let outcome = match input.get(0).and_then(Value::as_str) {
        Some("success") => Publication::Found(()),
        Some("failed") => Publication::Failed,
        _ => Publication::Aborted,
    };
    let (mut history, timing, now) = facts(state);
    match history.settle(&timing, now, outcome) {
        Settlement::Replace(()) => host.call("publish", stamp),
        Settlement::Failure { use_previous } => {
            host.call("fail", stamp)?;
            host.call(if use_previous { "cached" } else { "empty" }, Value::Null)
        }
        Settlement::Cancelled => Ok(Value::Null),
    }
}
