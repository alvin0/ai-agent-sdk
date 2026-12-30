//! Discovery and request effects for JSON-RPC peers.
mod injected;
pub use injected::*;
mod team;
pub use crate::core::a2a::{
    injected::{ClientEvent, ClientEvents, ClientResponse},
    links::{UnlinkReport, UnlinkStatus},
};
use crate::observability::Logger;
pub use team::A2aRegistration;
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
    factory: Option<ClientFactory>,
    io: Transport,
    client: Option<Client>,
    logger: Option<Logger>,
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
        let operation = self
            .events
            .scoped(self.logger.clone())
            .begin("a2a-client-link", &["agent-card-resolve"]);
        let result = self.resolve().await;
        operation.finish(status(&result));
        result.map_err(Failure::error)
    }
    async fn resolve(mut self) -> Outcome<AgentLink> {
        let count = u8::from(self.client.is_some())
            + u8::from(self.card.is_some())
            + u8::from(!self.options.base_url.is_empty());
        crate::core::a2a::links::source(count)?;
        self.options.validate_limits()?;
        if self.client.is_some() {
            let id = self.options.direct_id()?;
            return Ok(self.connected(id, None, String::new()));
        }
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
        if let Some(factory) = self.factory.take() {
            let limit = Limit::new(&self.options, None);
            self.client = Some(limit.run(factory(card.clone())).await?);
        }
        Ok(self.connected(id, Some(card), endpoint))
    }
    fn connected(self, id: String, card: Option<AgentCard>, endpoint: String) -> AgentLink {
        AgentLink {
            logger: self.logger,
            client: self.client,

            card,
            options: self.options,
            id,
            endpoint,
            io: self.io,
            link: LinkState::default(),
            start: Instant::now(),
            events: self.events,
            listen: self.listen,
        }
    }
    async fn discover(&self) -> Outcome<AgentCard> {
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
        let limit = Limit::new(&self.options, None);
        let mut body = limit.run(self.io.open(&self.options, request)).await?;
        let data = transport::bytes(body.body()?, &self.options, &limit).await;
        body.finish(data.is_err()).await?;
        Ok(serde_json::from_slice(&data?).map_err(A2aError::from)?)
    }
}

/// A discovered agent with an owned HTTP pool and context cache.
pub struct AgentLink {
    card: Option<AgentCard>,
    options: LinkOptions,
    id: String,
    endpoint: String,
    io: Transport,
    client: Option<Client>,
    logger: Option<Logger>,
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
            factory: None,
            client: None,
            logger: None,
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
    /// The supplied or discovered card. Absent on a directly injected client.
    pub fn agent_card(&self) -> Option<&AgentCard> {
        self.card.as_ref()
    }

    /// Send a message, reducing events to one reply when the peer supports streaming.
    pub async fn send(&mut self, input: SendMessage) -> Result<AgentReply> {
        self.send_with_options(input, RequestOptions::default()).await
    }
    /// Send with per-call cancellation. Interrupted reads wait up to the configured teardown limit.
    pub async fn send_with_signal(&mut self, input: SendMessage, signal: &crate::Cancel) -> Result<AgentReply> {
        self.send_with_options(
            input,
            RequestOptions {
                signal: signal.clone(),
                ..Default::default()
            },
        )
        .await
    }

    async fn execute(
        &mut self,
        input: SendMessage,
        events: &evidence::Observer,
        options: RequestOptions,
    ) -> Result<AgentReply> {
        let operation = events.begin("a2a-client-link", &["send"]);
        let result = self.dispatch(input, events, options).await;
        operation.finish(status(&result));
        result.map_err(Failure::error)
    }
    async fn dispatch(
        &mut self,
        input: SendMessage,
        events: &evidence::Observer,
        options: RequestOptions,
    ) -> Outcome<AgentReply> {
        if let Some(reason) = options.signal.reason() {
            return Err(Failure::abort(reason));
        }
        let now = || self.start.elapsed().as_secs_f64() * 1000.0;
        let mut call = self.link.prepare(input, &self.options, now())?;
        let stream = self.options.streaming == Some(true);
        let log = stream.then(|| events.begin("a2a-client-link", &["stream"]));
        let signal = options.signal.clone();
        let limit = Limit::new(&self.options, Some(&signal));
        let result = async {
            if let Some(client) = &self.client {
                return self.invoke(client, &mut call, (options, &limit)).await;
            }
            let request = self.request(&mut call, stream, options);
            let mut body = limit.run(self.io.open(&self.options, request)).await?;
            let read = self.read(&call, body.body()?, &limit).await;
            body.finish(read.is_err()).await?;
            read
        }
        .await;
        if let Some(log) = log {
            log.finish(status(&result));
        }
        Ok(match result? {
            Reply::Stream(updates) => self.link.finish_stream(call, *updates, (&self.options, now())),
            Reply::Typed(event) => self.link.finish_event(call, *event, (&self.id, &self.options, now())),
            Reply::Unary(bytes) => self.link.finish(call, &bytes, (&self.options, now())),
        }?)
    }
    fn request(&self, call: &mut Outbound, stream: bool, options: RequestOptions) -> HttpRequest {
        let mut headers = options.service_parameters;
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
    async fn read(&self, call: &Outbound, body: &mut dyn ResponseBody, limit: &Limit<'_>) -> Outcome<Reply> {
        if self.options.streaming != Some(true) {
            return Ok(Reply::Unary(transport::bytes(body, &self.options, limit).await?));
        }
        let mut updates = Box::new(Updates::new(call, &self.options));
        let mut received = 0usize;
        loop {
            let chunk = limit.next(body).await?;
            if let Some(piece) = chunk.as_ref() {
                received = received.saturating_add(piece.len());
                self.options.check_size(received)?;
            }
            updates.try_push(chunk.as_deref(), |e| {
                (self.listen)(e);
                limit.check()
            })?;
            if chunk.is_none() {
                return Ok(Reply::Stream(updates));
            }
        }
    }
}
enum Reply {
    Typed(Box<ClientEvent>),
    Unary(Vec<u8>),
    Stream(Box<Updates>),
}
type Outcome<T> = std::result::Result<T, Failure>;

enum Failure {
    Aborted(A2aError),
    Failed(A2aError),
}

impl Failure {
    fn timeout() -> Self {
        Self::abort("The operation was aborted due to timeout")
    }

    fn abort(reason: &str) -> Self {
        Self::Aborted(A2aError(reason.to_owned()))
    }

    fn error(self) -> A2aError {
        match self {
            Self::Aborted(error) | Self::Failed(error) => error,
        }
    }
}
impl From<A2aError> for Failure {
    fn from(error: A2aError) -> Self {
        Self::Failed(error)
    }
}
fn status<T>(result: &Outcome<T>) -> IntegrationStatus {
    match result {
        Ok(_) => IntegrationStatus::Success,
        Err(Failure::Aborted(_)) => IntegrationStatus::Aborted,
        Err(Failure::Failed(_)) => IntegrationStatus::Error,
    }
}

struct Limit<'a> {
    end: Instant,
    signal: Option<&'a crate::Cancel>,
}

impl<'a> Limit<'a> {
    fn new(options: &LinkOptions, signal: Option<&'a crate::Cancel>) -> Self {
        Self {
            end: Instant::now() + Duration::from_millis(options.timeout_ms.into()),
            signal,
        }
    }

    fn check(&self) -> Outcome<()> {
        if let Some(reason) = self.signal.and_then(crate::Cancel::reason) {
            return Err(Failure::abort(reason));
        }
        if Instant::now() >= self.end {
            return Err(Failure::timeout());
        }
        Ok(())
    }

    async fn next(&self, body: &mut dyn ResponseBody) -> Outcome<Option<Vec<u8>>> {
        self.check()?;
        let next = self.run(body.next_chunk()).await?;
        self.check()?;
        Ok(next)
    }

    async fn run<T>(&self, read: impl Future<Output = Result<T>>) -> Outcome<T> {
        let operation = timeout_at(self.end, read);
        let reply = match self.signal {
            Some(signal) => tokio::select! {
                biased;
                reason=signal.cancelled()=>return Err(Failure::abort(reason)),
                result=operation=>result,
            },
            None => operation.await,
        };
        reply.map_err(|_| Failure::timeout())?.map_err(Into::into)
    }
}
