//! Run one producer per active credential. The core owns reuse, flight
//! admission, invalidation and publication rights.
use crate::core::composition::credentials::{self, Admission, Flight, TokenCache};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::watch;

type Reply<T, E> = Option<Result<T, E>>;
type Receiver<T, E> = watch::Receiver<Reply<T, E>>;

pub(crate) enum Stopped {
    Runtime,
    Producer,
}

pub(crate) trait Key: Clone + Send + 'static {
    type Token: Clone + Send + Sync + 'static;
    type Error: Clone + From<Stopped> + Send + Sync + 'static;

    fn reusable(&self, held: &Self, token: &Self::Token) -> bool;
    fn same_grant(&self, active: &Self) -> bool;
}

struct Pending<K: Key> {
    key: K,
    reply: Receiver<K::Token, K::Error>,
}

struct State<K: Key> {
    entries: TokenCache<(K, K::Token)>,
    pending: Option<Pending<K>>,
}

enum Effect<K: Key> {
    Reuse(K::Token),
    Join(Receiver<K::Token, K::Error>),
    Start(
        Flight,
        watch::Sender<Reply<K::Token, K::Error>>,
        Receiver<K::Token, K::Error>,
    ),
}

impl<K: Key> State<K> {
    fn finish(&mut self, flight: Flight, key: K, token: Option<&K::Token>) {
        if self.entries.current(flight) {
            self.pending = None;
        }
        if let Some(token) = token {
            self.entries.publish(flight, (key, token.clone()));
        }
    }

    fn admit(&mut self, key: &K) -> Result<Effect<K>, K::Error> {
        let decision = credentials::admit(
            self.entries.entry(),
            |(held, token)| Ok(key.reusable(held, token)),
            || {
                Ok::<_, K::Error>(
                    self.pending
                        .as_ref()
                        .filter(|active| key.same_grant(&active.key) && active.reply.has_changed().is_ok()),
                )
            },
        )?;
        Ok(match decision {
            Admission::Reuse((_, token)) => Effect::Reuse(token.clone()),
            Admission::Join(active) => Effect::Join(active.reply.clone()),
            Admission::Refresh => {
                let (tx, rx) = watch::channel(None);
                self.pending = Some(Pending {
                    key: key.clone(),
                    reply: rx.clone(),
                });
                Effect::Start(self.entries.start(), tx, rx)
            }
        })
    }
}

pub(crate) struct Shared<K: Key>(Mutex<State<K>>);

impl<K: Key> Shared<K> {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(State {
            entries: TokenCache::default(),
            pending: None,
        })))
    }

    fn state(&self) -> MutexGuard<'_, State<K>> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn invalidate(&self) {
        self.state().entries.invalidate()
    }

    pub(crate) async fn acquire(
        self: &Arc<Self>,
        key: K,
        work: impl Future<Output = Result<K::Token, K::Error>> + Send + 'static,
    ) -> Result<K::Token, K::Error> {
        let effect = self.state().admit(&key)?;
        let mut receiver = match effect {
            Effect::Reuse(value) => return Ok(value),
            Effect::Join(receiver) => receiver,
            Effect::Start(flight, send, receive) => {
                let state = self.clone();
                let handle = tokio::runtime::Handle::try_current().map_err(|_| K::Error::from(Stopped::Runtime))?;
                handle.spawn(async move {
                    let result = work.await;
                    let mut held = state.state();
                    held.finish(flight, key, result.as_ref().ok());
                    let _ = send.send(Some(result));
                });
                receive
            }
        };
        let _ = receiver.changed().await;
        receiver
            .borrow_and_update()
            .clone()
            .unwrap_or_else(|| Err(Stopped::Producer.into()))
    }
}
