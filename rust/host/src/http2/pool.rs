//! Own the independent reqwest clients needed for bounded concurrent HTTP/2 streams.
use super::{HostError, Http2Settings, HttpRequest};
use crate::core::io::HttpResponse;
use reqwest::{Certificate, Client, ClientBuilder, Url};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Instant,
};

type Response = HttpResponse<Option<reqwest::Response>>;

pub(super) struct Pool {
    settings: Http2Settings,
    roots: Option<Vec<Certificate>>,
    state: Mutex<State>,
}

struct State {
    first: Option<Client>,
    origins: HashMap<String, Origin>,
}

#[derive(Default)]
struct Origin {
    sessions: Vec<Arc<Connection>>,
    fallback: Option<(Instant, Client)>,
}

struct Connection {
    client: Client,
    idle: Mutex<Instant>,
}

struct Slot(Arc<Connection>);
impl Drop for Slot {
    fn drop(&mut self) {
        if let Ok(mut last) = self.0.idle.lock() {
            *last = Instant::now();
        }
    }
}

impl Connection {
    fn active(self: &Arc<Self>) -> u32 {
        u32::try_from(Arc::strong_count(self).saturating_sub(1)).unwrap_or(u32::MAX)
    }
}

impl Origin {
    fn retain(&mut self, settings: Http2Settings) -> bool {
        self.sessions.retain(|session| {
            session.active() != 0
                || session
                    .idle
                    .lock()
                    .is_ok_and(|last| last.elapsed() < settings.idle_timeout)
        });
        if self
            .fallback
            .as_ref()
            .is_some_and(|(start, _)| start.elapsed() >= settings.fallback_ttl)
        {
            self.fallback = None;
        }
        self.fallback.is_some() || !self.sessions.is_empty()
    }
}

impl Pool {
    pub(super) fn new(settings: Http2Settings, roots: Option<Vec<Certificate>>) -> Result<Self, HostError> {
        let first = build(settings, roots.as_deref(), false)?;
        Ok(Self {
            settings,
            roots,
            state: Mutex::new(State {
                first: Some(first),
                origins: HashMap::new(),
            }),
        })
    }

    fn checkout(&self, key: &str) -> Result<(Client, Option<Slot>), HostError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| HostError::Other("HTTP/2 pool unavailable".into()))?;
        state.origins.retain(|_, origin| origin.retain(self.settings));
        if let Some(origin) = state.origins.get(key) {
            if let Some((_, client)) = &origin.fallback {
                return Ok((client.clone(), None));
            }
            if let Some(session) = origin
                .sessions
                .iter()
                .find(|session| self.settings.available(session.active()))
            {
                return Ok((session.client.clone(), Some(Slot(session.clone()))));
            }
        }
        let client = match state.first.take() {
            Some(client) => client,
            None => build(self.settings, self.roots.as_deref(), false)?,
        };
        let connection = Arc::new(Connection {
            client: client.clone(),
            idle: Mutex::new(Instant::now()),
        });
        state
            .origins
            .entry(key.to_owned())
            .or_default()
            .sessions
            .push(connection.clone());
        Ok((client, Some(Slot(connection))))
    }

    fn remember(&self, key: &str) {
        let Ok(client) = build(self.settings, self.roots.as_deref(), true) else {
            return;
        };
        if let Ok(mut state) = self.state.lock()
            && let Some(origin) = state.origins.get_mut(key)
        {
            origin.fallback = Some((Instant::now(), client));
            origin.sessions.clear();
        }
    }

    pub(super) async fn exchange(&self, request: HttpRequest) -> Result<Response, HostError> {
        let url = Url::parse(&request.url).map_err(|_| HostError::Other("Invalid HTTP URL".into()))?;
        let origin = url.origin().ascii_serialization();
        let (client, slot) = self.checkout(&origin)?;
        let mut response = crate::client::observed(&client, request, |http2| {
            if slot.is_some() && !http2 && url.scheme() == "https" && !self.settings.require_http2 {
                self.remember(&origin);
            }
        })
        .await?;
        if let (Some(body), Some(slot)) = (&mut response.body, slot) {
            body.extensions_mut().insert(Arc::new(slot));
        }
        Ok(response)
    }
}

fn build(settings: Http2Settings, roots: Option<&[Certificate]>, fallback: bool) -> Result<Client, HostError> {
    let configure = |builder: ClientBuilder| {
        let builder = builder
            .connect_timeout(settings.connect_timeout)
            .pool_idle_timeout(settings.idle_timeout);
        if fallback {
            builder.http1_only()
        } else if settings.require_http2 {
            builder.http2_prior_knowledge()
        } else {
            builder
        }
    };
    match roots {
        Some(roots) => crate::client::build(roots, &configure),
        None => crate::client::configured(&configure),
    }
}
