//! The same search drives listing, explicit resolution and preparation. No discovery
//! lock is held while an adapter or failure observer is running.
use crate::routing::constants::{AUTH_COOLDOWN_MS, QUOTA_COOLDOWN_MS, RATE_LIMIT_COOLDOWN_MS, TRANSIENT_COOLDOWN_MS};
use crate::{
    io::{AbortSignal, Host, Value, bridge::callback_error},
    routing::{FailoverClassification, classify_failure},
};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Provider work to perform before opening an output stream.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Discovery {
    /// Return the first non-empty list. A lack of answers is not an error.
    List,
    /// Look up an explicit id without tripping a cooldown. Keep the last error.
    Resolve,
    /// Bind the dispatch to a successful member, applying normal failover policy.
    Prepare,
}

pub(crate) trait Catalog {
    type Answer;
    type Error;
    async fn read(&self, member: u32) -> Result<Option<Self::Answer>, Self::Error>;
    async fn aborted(&self) -> Result<bool, Self::Error>;
    async fn eligible(&self, error: &Self::Error) -> Result<bool, Self::Error>;
    async fn trip(&self, member: u32, tried: &[u32], error: &Self::Error) -> Result<(), Self::Error>;
}

impl Discovery {
    pub(crate) fn advertised(self, empty: bool) -> bool {
        self != Self::List || !empty
    }

    pub(crate) fn target<T>(pinned: Option<T>, requested: T) -> T {
        pinned.unwrap_or(requested)
    }

    pub(crate) fn rebase<T>(self, provider: T, requested: T) -> (T, Option<T>) {
        (provider, (self != Self::List).then_some(requested))
    }

    pub(crate) fn next_member<E>(
        order: Vec<u32>,
        mut tried: impl FnMut(u32) -> Result<bool, E>,
    ) -> Result<Option<u32>, E> {
        for member in order {
            if !tried(member)? {
                return Ok(Some(member));
            }
        }
        Ok(None)
    }

    pub(crate) async fn search<C: Catalog>(self, order: Vec<u32>, catalog: &C) -> Result<Option<C::Answer>, C::Error> {
        let mut failure = None;
        let mut tried = Vec::new();
        for member in order {
            tried.push(member);
            let cause = match catalog.read(member).await {
                Ok(Some(answer)) => return Ok(Some(answer)),
                Ok(None) => continue,
                Err(error) => error,
            };
            if catalog.aborted().await? {
                return Err(cause);
            }
            match self {
                Self::List => continue,
                Self::Resolve => failure = Some(cause),
                Self::Prepare if catalog.eligible(&cause).await? => {
                    catalog.trip(member, &tried, &cause).await?;
                    failure.get_or_insert(cause);
                }
                Self::Prepare if failure.is_none() => return Err(cause),
                Self::Prepare => {}
            }
        }
        failure.map_or(Ok(None), Err)
    }
}

struct Call<'a, H> {
    host: &'a H,
    signal: &'a AbortSignal,
}

impl<H: Host> Catalog for Call<'_, H> {
    type Answer = Value;
    type Error = Value;
    async fn read(&self, member: u32) -> Result<Option<Value>, Value> {
        let value = self
            .host
            .call("member", json!(member), self.signal)
            .await
            .map_err(callback_error)?;
        Ok((!value.is_null()).then_some(value))
    }
    async fn aborted(&self) -> Result<bool, Value> {
        self.host
            .call("aborted", Value::Null, self.signal)
            .await
            .map(|v| v == true)
            .map_err(callback_error)
    }
    async fn eligible(&self, _: &Value) -> Result<bool, Value> {
        self.host
            .call("eligible", Value::Null, self.signal)
            .await
            .map(|v| v == true)
            .map_err(callback_error)
    }
    async fn trip(&self, member: u32, tried: &[u32], _: &Value) -> Result<(), Value> {
        self.host
            .call("trip", json!({"member":member,"tried":tried}), self.signal)
            .await
            .map_err(callback_error)?;
        Ok(())
    }
}

/// Discover through an opaque binding, preserving the original error handle.
pub async fn discover(
    host: &impl Host,
    signal: &AbortSignal,
    discovery: Discovery,
    order: Vec<u32>,
) -> Result<Value, Value> {
    match discovery.search(order, &Call { host, signal }).await? {
        Some(value) => Ok(value),
        None if discovery == Discovery::List => Ok(Value::Null),
        None => Err(Value::Null),
    }
}

/// Shared default cooldown in milliseconds. A missing provider delay is NaN.
pub fn cooldown(code: &str, requested: f64) -> f64 {
    match classify_failure(code) {
        FailoverClassification::Authentication => f64::from(AUTH_COOLDOWN_MS),
        FailoverClassification::Quota if requested.is_nan() => f64::from(QUOTA_COOLDOWN_MS),
        FailoverClassification::RateLimit if requested.is_nan() => f64::from(RATE_LIMIT_COOLDOWN_MS),
        FailoverClassification::Quota | FailoverClassification::RateLimit => requested,
        _ => f64::from(TRANSIENT_COOLDOWN_MS),
    }
}
