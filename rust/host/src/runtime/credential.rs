//! Share expiring credentials between requests, models and runtimes.
use crate::Error;
use crate::core::composition::credentials::{self, Admission, Flight, TokenCache};
use std::{
    future::Future,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, SystemTime},
};
use tokio::sync::watch;

/// A refresh operation owned by the application. No automatic retries.
/// Implementations should bound I/O and omit credentials from errors.
pub trait CredentialSource: Send + Sync + 'static {
    /// Obtain a new token. Refresh may outlive the request that triggered it.
    fn refresh(&self) -> impl Future<Output = Result<AccessToken, Error>> + Send;
}

/// A raw bearer value and its absolute expiration. No Debug output.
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

type Reply = Option<Result<String, Error>>;
type Receiver = watch::Receiver<Reply>;

#[derive(Default)]
struct State {
    tokens: TokenCache<AccessToken>,
    pending: Option<Receiver>,
}

enum Effect {
    Return(String),
    Await(Receiver),
    Refresh(Flight, watch::Sender<Reply>, Receiver),
}

impl State {
    fn admit(&mut self, margin: Duration) -> Result<Effect, Error> {
        let decision = credentials::admit(
            self.tokens.entry(),
            |token| Ok(token.usable(margin)),
            || Ok::<_, Error>(self.pending.as_ref().filter(|r| r.has_changed().is_ok())),
        )?;
        Ok(match decision {
            Admission::Reuse(token) => Effect::Return(token.value.clone()),
            Admission::Join(receiver) => Effect::Await(receiver.clone()),
            Admission::Refresh => {
                let (send, receive) = watch::channel(None);
                self.pending = Some(receive.clone());
                Effect::Refresh(self.tokens.start(), send, receive)
            }
        })
    }
}

/// A single-flight cache. Clone the Arc to share one source across providers.
pub struct Credentials<S> {
    source: S,
    margin: Duration,
    state: Mutex<State>,
}

impl<S: CredentialSource> Credentials<S> {
    /// Start empty. Refresh when at most `margin` remains. A freshly acquired
    /// token inside the margin is served once if it has not already expired.
    pub fn new(source: S, margin: Duration) -> Arc<Self> {
        Arc::new(Self {
            source,
            margin,
            state: Mutex::default(),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Discard the current credential. A pending refresh remains shared.
    pub fn invalidate(&self) {
        self.state().tokens.invalidate();
    }

    /// Resolve on a Tokio runtime. Dropping any caller leaves other waiters
    /// subscribed to the same result, including failures. Failures are never cached.
    pub async fn resolve(self: &Arc<Self>) -> Result<String, Error> {
        let effect = self.state().admit(self.margin)?;
        let mut receiver = match effect {
            Effect::Return(value) => return Ok(value),
            Effect::Await(receiver) => receiver,
            Effect::Refresh(flight, send, receive) => {
                let cache = Arc::clone(self);
                let handle = tokio::runtime::Handle::try_current()
                    .map_err(|_| Error::host("Credential refresh requires a Tokio runtime"))?;
                handle.spawn(async move {
                    let result = cache.source.refresh().await;
                    cache.settle(flight, send, result);
                });
                receive
            }
        };
        let _ = receiver.changed().await;
        receiver
            .borrow_and_update()
            .clone()
            .unwrap_or_else(|| Err(Error::host("Credential refresh stopped")))
    }

    fn settle(&self, flight: Flight, reply: watch::Sender<Reply>, result: Result<AccessToken, Error>) {
        let mut state = self.state();
        if state.tokens.current(flight) {
            state.pending = None;
        }
        let value = result.and_then(|token| {
            if !token.usable(Duration::ZERO) {
                return Err(Error::host("Credential source returned an expired token"));
            }
            let value = token.value.clone();
            state.tokens.publish(flight, token);
            Ok(value)
        });
        let _ = reply.send(Some(value));
    }
}
