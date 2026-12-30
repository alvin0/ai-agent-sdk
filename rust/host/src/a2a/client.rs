//! Discovery and request effects for JSON-RPC peers.
mod port;
mod team;
mod transport;
use super::{A2aError, AgentCard, AgentReply, HttpRequest, HttpResponse, LinkOptions, SendMessage, evidence};
pub use crate::core::a2a::binding::Binding;
pub use crate::core::a2a::updates::{StreamResponse, UpdateKind};
use crate::{
    IntegrationStatus, OperationEvidence,
    core::a2a::{
        peer::{LinkState, Outbound},
        updates::Updates,
    },
};
pub use port::*;
use std::sync::Arc;
use tokio::time::{Duration, Instant, timeout_at};
use transport::Transport;
pub use transport::{ReadFuture, ResponseBody};

type Result<T> = std::result::Result<T, A2aError>;
type Listener = Arc<dyn Fn(&StreamResponse) + Send + Sync>;

/// Link discovery and per-call hooks. A validated card can replace the discovery request.
pub struct LinkBuilder {
    options: LinkOptions,
    card: Option<AgentCard>,
    io: Transport,
    listen: Listener,
    events: evidence::Observer,
}

impl LinkBuilder {
    /// Use this card and skip discovery. Its advertised endpoints are still checked.
    pub fn agent_card(mut self, card: AgentCard) -> Self {
        self.card = Some(card);
        self
    }
    /// Override HTTP delivery. The transport must not follow redirects internally.
    pub fn fetch<F, B>(mut self, fetch: impl Fn(HttpRequest) -> F + Send + Sync + 'static) -> Self
    where
        F: Future<Output = Result<HttpResponse<B>>> + Send + 'static,
        B: ResponseBody + 'static,
    {
        self.io.install(fetch);
        self
    }
    /// Check advertised and contacted URLs after built-in checks. Disabled by default.
    pub fn validate_endpoint(mut self, check: impl Fn(&str) -> Result<()> + Send + Sync + 'static) -> Self {
        self.io.check(check);
        self
    }
    /// Observe admitted events in arrival order, before reduction. Disabled by default.
    pub fn on_stream_event(mut self, listener: impl Fn(&StreamResponse) + Send + Sync + 'static) -> Self {
        self.listen = Arc::new(listener);
        self
    }
    /// Receive privacy-safe logical and attempt evidence. Disabled by default.
    pub fn on_evidence(mut self, callback: impl Fn(OperationEvidence) + Send + Sync + 'static) -> Self {
        self.events = evidence::Observer::new(callback);
        self
    }
    /// Connect using the supplied card or the default well-known location.
    pub async fn connect(self) -> Result<AgentLink> {
        let operation = self.events.begin("a2a-client-link", &["agent-card-resolve"]);
        let result = self.resolve().await;
        operation.finish(status(&result));
        result
    }
    async fn resolve(mut self) -> Result<AgentLink> {
        self.io.init()?;
        let card = match self.card.take() {
            Some(card) => card,
            None => self.discover().await?,
        };
        card.validate(&self.options)?;
        for interface in &card.supported_interfaces {
            self.io.endpoint(&self.options, &interface.url)?;
        }
        let (binding, address) = Binding::select(&card, self.options.legacy_compat)?;
        self.options.binding = binding;
        let endpoint = address.to_owned();
        let id = self.options.resolve(&card)?;
        Ok(AgentLink {
            card,
            options: self.options,
            id,
            endpoint,
            io: self.io,
            link: LinkState::default(),
            start: Instant::now(),
            events: self.events,
            listen: self.listen,
        })
    }
    async fn discover(&self) -> Result<AgentCard> {
        let endpoint = self.io.endpoint(&self.options, &self.options.base_url)?;
        let address = endpoint
            .join(&self.options.card_path)
            .map_err(|_| A2aError("Invalid A2A card URL".into()))?;
        let request = HttpRequest {
            url: address.to_string(),
            method: "GET".into(),
            body: None,
            headers: Vec::new(),
        };
        let end = deadline(&self.options);
        let mut body = bounded(end, self.io.open(&self.options, request)).await?;
        let data = bounded(end, transport::bytes(body.as_mut(), &self.options)).await;
        if data.is_err() {
            transport::close(body, &self.options).await?;
        }
        Ok(serde_json::from_slice(&data?)?)
    }
}

/// A discovered agent with an owned HTTP pool and context cache.
pub struct AgentLink {
    card: AgentCard,
    options: LinkOptions,
    id: String,
    endpoint: String,
    io: Transport,
    link: LinkState,
    start: Instant,
    events: evidence::Observer,
    listen: Listener,
}
impl AgentLink {
    /// Connect over HTTP without transport overrides. Redirects are disabled by default.
    pub async fn connect(options: LinkOptions) -> Result<Self> {
        Self::builder(options).connect().await
    }
    /// Configure card discovery, transport overrides or observers.
    pub fn builder(options: LinkOptions) -> LinkBuilder {
        LinkBuilder {
            options,
            card: None,
            io: Transport::default(),
            listen: Arc::new(|_| ()),
            events: Default::default(),
        }
    }
    /// Negotiated protocol identifier for the team's roster.
    pub const fn protocol(&self) -> &'static str {
        "a2a/1.0"
    }
    /// The configured remote id, defaulting to the card's name.
    pub fn agent_id(&self) -> &str {
        &self.id
    }
    /// The supplied or discovered card.
    pub fn agent_card(&self) -> &AgentCard {
        &self.card
    }

    /// Send a message, reducing events to one reply when the peer supports streaming.
    pub async fn send(&mut self, input: SendMessage) -> Result<AgentReply> {
        self.execute(input, &self.events.clone(), None).await
    }
    async fn execute(
        &mut self,
        input: SendMessage,
        events: &evidence::Observer,
        signal: Option<&crate::Cancel>,
    ) -> Result<AgentReply> {
        let operation = events.begin("a2a-client-link", &["send"]);
        let dispatch = self.dispatch(input, events);
        let result = match signal {
            Some(signal) => tokio::select! {
                biased;
                reason=signal.cancelled()=>return Err(A2aError(reason.into())),
                reply=dispatch=>reply,
            },
            None => dispatch.await,
        };
        operation.finish(status(&result));
        result
    }
    async fn dispatch(&mut self, input: SendMessage, events: &evidence::Observer) -> Result<AgentReply> {
        let now = || self.start.elapsed().as_secs_f64() * 1000.0;
        let mut call = self.link.prepare(input, &self.options, now())?;
        let stream = self.options.streaming == Some(true);
        let log = stream.then(|| events.begin("a2a-client-link", &["stream"]));
        let request = self.request(&mut call, stream);
        let end = deadline(&self.options);
        let result = async {
            let mut body = bounded(end, self.io.open(&self.options, request)).await?;
            let read = bounded(end, self.read(&call, body.as_mut(), stream)).await;
            if read.is_err() {
                transport::close(body, &self.options).await?;
            }
            read
        }
        .await;
        if let Some(log) = log {
            log.finish(status(&result));
        }
        match result? {
            Reply::Stream(updates) => self.link.finish_stream(call, *updates, (&self.options, now())),
            Reply::Unary(bytes) => self.link.finish(call, &bytes, (&self.options, now())),
        }
    }
    fn request(&self, call: &mut Outbound, stream: bool) -> HttpRequest {
        let mut headers = self.options.service_parameters.clone();
        let binding = self.options.binding;
        let accept = binding.accept(stream);
        headers.insert("a2a-version".into(), binding.version().into());
        headers.insert("accept".into(), accept.into());
        headers.insert("content-type".into(), "application/json".into());
        HttpRequest {
            method: "POST".into(),
            url: binding.endpoint(&self.endpoint, stream),
            headers: headers.into_iter().collect(),
            body: Some(std::mem::take(&mut call.body)),
        }
    }
    async fn read(&self, call: &Outbound, body: &mut dyn ResponseBody, stream: bool) -> Result<Reply> {
        if !stream {
            return Ok(Reply::Unary(transport::bytes(body, &self.options).await?));
        }
        let mut updates = Box::new(Updates::new(call, &self.options));
        let mut received = 0usize;
        loop {
            let chunk = body.next_chunk().await?;
            if let Some(piece) = chunk.as_ref() {
                received = received.saturating_add(piece.len());
                self.options.check_size(received)?;
            }
            updates.push(chunk.as_deref(), |e| (self.listen)(e))?;
            if chunk.is_none() {
                return Ok(Reply::Stream(updates));
            }
        }
    }
}
enum Reply {
    Unary(Vec<u8>),
    Stream(Box<Updates>),
}
const TIMED_OUT: &str = "The operation was aborted due to timeout";
fn status<T>(result: &Result<T>) -> IntegrationStatus {
    match result {
        Ok(_) => IntegrationStatus::Success,
        Err(error) if error.0 == TIMED_OUT => IntegrationStatus::Aborted,
        Err(_) => IntegrationStatus::Error,
    }
}
fn deadline(options: &LinkOptions) -> Instant {
    Instant::now() + Duration::from_millis(options.timeout_ms.into())
}
async fn bounded<T>(end: Instant, read: impl Future<Output = Result<T>>) -> Result<T> {
    timeout_at(end, read).await.map_err(|_| A2aError(TIMED_OUT.into()))?
}
