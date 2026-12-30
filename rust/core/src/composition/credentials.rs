//! Single-flight admission and publication. A host owns the opaque credential
//! data, clock, equality checks, and the mechanism used to wait for a reply.

/// Only the latest exchange can update the held credential.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flight(u64);

/// One completed entry and a generation for detaching stale refreshes.
pub struct TokenCache<T> {
    epoch: u64,
    entry: Option<T>,
}

impl<T> Default for TokenCache<T> {
    fn default() -> Self {
        Self { epoch: 0, entry: None }
    }
}

impl<T> TokenCache<T> {
    /// Look up the last successful exchange, even if a refresh is pending.
    pub fn entry(&self) -> Option<&T> {
        self.entry.as_ref()
    }

    /// Discard a completed entry without cancelling or detaching a pending exchange.
    pub fn invalidate(&mut self) {
        self.entry = None;
    }

    /// A new exchange supersedes the previous right to publish or clear the pending slot.
    pub fn start(&mut self) -> Flight {
        self.epoch = self.epoch.wrapping_add(1);
        Flight(self.epoch)
    }

    /// A detached exchange may still deliver its answer to its own waiters.
    pub fn current(&self, flight: Flight) -> bool {
        self.epoch == flight.0
    }

    /// Publish only if the exchange is still current after reading the result.
    pub fn publish(&mut self, flight: Flight, token: T) {
        if self.current(flight) {
            self.entry = Some(token);
        }
    }
}

/// Read a completed credential first. Only check for matching work on a miss.
pub enum Admission<T, P> {
    /// Return this token directly.
    Reuse(T),
    /// Wait for the same exchange without inheriting another caller's cancellation.
    Join(P),
    /// Start a new exchange.
    Refresh,
}

/// Preserve lazy identity and clock checks. A changed revision invalidates a
/// completed entry but callers sharing the same grant can join a pending exchange.
pub fn admit<T, P, E>(
    held: Option<T>,
    reusable: impl FnOnce(&T) -> Result<bool, E>,
    pending: impl FnOnce() -> Result<Option<P>, E>,
) -> Result<Admission<T, P>, E> {
    if let Some(value) = held
        && reusable(&value)?
    {
        return Ok(Admission::Reuse(value));
    }
    Ok(pending()?.map_or(Admission::Refresh, Admission::Join))
}

/// An expiry exactly at the refresh boundary is already due. External OAuth
/// clocks can include fractional or nonfinite milliseconds.
pub fn exchange_due(expiry: f64, refresh: Option<f64>, now: f64, margin: f64) -> bool {
    let advisory = refresh.map_or(f64::INFINITY, |seconds| expiry - seconds * 1_000.0);
    let threshold = expiry - margin;
    !advisory.is_nan() && !threshold.is_nan() && threshold.min(advisory) <= now
}

pub use crate::leaf::api_key::ApiKeyRejection;

/// Trim surrounding whitespace and validate a printable ASCII key.
pub fn normalize_api_key(raw: &str) -> Result<&str, ApiKeyRejection> {
    crate::leaf::api_key::check(raw)
}

/// Validate and normalize a key with diagnostics that identify its provider and source, never its value.
pub fn assert_usable_api_key<'a>(
    raw: &'a str,
    provider: &str,
    reference: &str,
) -> Result<&'a str, crate::run_engine::agent::Error> {
    use crate::leaf::{api_key, error_codes};
    normalize_api_key(raw).map_err(|reason| {
        let key = match reason {
            ApiKeyRejection::Empty => "empty",
            ApiKeyRejection::IllegalCharacters => "illegalCharacters",
        };
        crate::run_engine::agent::Error::model(
            error_codes::INVALID_CREDENTIAL,
            api_key::refusal(key, provider, reference),
        )
    })
}
