//! Share expiring credentials between requests, models and runtimes.
use super::slot::{Key, Shared, Stopped};
use crate::Error;
use crate::core::composition::credentials;
use std::{
    future::Future,
    sync::Arc,
    time::{Duration, SystemTime},
};

/// A refresh operation owned by the application. No automatic retries.
/// Implementations should bound I/O and omit credentials from errors.
pub trait CredentialSource: Send + Sync + 'static {
    /// Obtain a new token. Refresh may outlive the request that triggered it.
    fn refresh(&self) -> impl Future<Output = Result<AccessToken, Error>> + Send;
}

/// A raw bearer value and its absolute expiration. No Debug output.
#[derive(Clone)]
pub struct AccessToken {
    value: String,
    expires_at: SystemTime,
}

impl AccessToken {
    /// Store the credential without an authentication scheme prefix.
    pub fn new(value: impl Into<String>, expires_at: SystemTime) -> Self {
        Self {
            value: value.into(),
            expires_at,
        }
    }

    fn usable(&self, margin: Duration) -> bool {
        self.expires_at.duration_since(SystemTime::now()).is_ok_and(|ttl| {
            !credentials::exchange_due(ttl.as_secs_f64() * 1000.0, None, 0.0, margin.as_secs_f64() * 1000.0)
        })
    }
}

impl From<Stopped> for Error {
    fn from(error: Stopped) -> Self {
        Error::host(match error {
            Stopped::Runtime => "Credential refresh requires a Tokio runtime",
            Stopped::Producer => "Credential refresh stopped",
        })
    }
}

#[derive(Clone)]
struct Single(Duration);

impl Key for Single {
    type Token = AccessToken;
    type Error = Error;
    fn reusable(&self, _held: &Self, token: &AccessToken) -> bool {
        token.usable(self.0)
    }
    fn same_grant(&self, _active: &Self) -> bool {
        true
    }
}

/// A single-flight cache. Clone the Arc to share one source across providers.
pub struct Credentials<S> {
    source: S,
    margin: Duration,
    state: Arc<Shared<Single>>,
}

impl<S: CredentialSource> Credentials<S> {
    /// Start empty. Refresh when at most `margin` remains. A freshly acquired
    /// token inside the margin is served once if it has not already expired.
    pub fn new(source: S, margin: Duration) -> Arc<Self> {
        Arc::new(Self {
            source,
            margin,
            state: Shared::new(),
        })
    }

    /// Discard the current credential. A pending refresh remains shared.
    pub fn invalidate(&self) {
        self.state.invalidate()
    }

    /// Resolve on a Tokio runtime. Dropping any caller leaves other waiters
    /// subscribed to the same result, including failures. Failures are never cached.
    pub async fn resolve(self: &Arc<Self>) -> Result<String, Error> {
        let owner = self.clone();
        self.state
            .acquire(Single(self.margin), async move {
                let token = owner.source.refresh().await?;
                if !token.usable(Duration::ZERO) {
                    return Err(Error::host("Credential source returned an expired token"));
                }
                Ok(token)
            })
            .await
            .map(|token| token.value)
    }
}
