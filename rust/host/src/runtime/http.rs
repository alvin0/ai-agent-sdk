//! A reusable streaming model backed by the SDK's Tokio HTTP client.
//! Local exchanges share one I/O thread per provider. A bounded channel
//! carries typed output to sessions on any executor.
#[cfg(feature = "wire-responses")]
mod codex;
#[cfg(all(feature = "wire-responses", feature = "wire-openai-chat-completions"))]
mod copilot;
#[cfg(all(feature = "wire-responses", feature = "wire-openai-chat-completions"))]
pub use copilot::CopilotModel;
mod effects;

enum Material {
    Token(String),
    #[cfg(feature = "wire-responses")]
    Headers(Vec<(String, String)>),
}

impl From<String> for Material {
    fn from(token: String) -> Self {
        Self::Token(token)
    }
}

pub use crate::core::provider_http::call::named::*;
use crate::{
    Error, Model, ModelRequest, ModelStream, TokioHost,
    core::{
        io::Host,
        model::StreamChunk,
        provider_http::call::{self, ProviderCall},
    },
};
use reqwest::Url;
use std::{future::Future, pin::Pin, rc::Rc, sync::Arc, task::Poll, time::Duration};
use tokio::{
    runtime::Builder,
    sync::{mpsc, oneshot},
    task::LocalSet,
};

/// Byte, event, chunk and idle limits for one streaming response.
pub use crate::core::http::SseLimits;
/// Wire format, credential scheme and decoder selected for an HTTP model.
pub use crate::core::provider_http::call::ModelProtocol;
/// Limits for retrying a provider request before it commits output.
pub use crate::core::provider_http::call::Retry;

#[derive(Clone, Default)]
struct Limits {
    head: Option<Duration>,
    attempt_ms: Option<u64>,
    body: Option<(usize, usize)>,
    stream: SseLimits,
}

type Resolve = dyn Fn() -> Pin<Box<dyn Future<Output = Result<Material, Error>> + Send>> + Send + Sync;
type Output = mpsc::Sender<(Vec<StreamChunk>, oneshot::Sender<()>)>;
type End = oneshot::Sender<Result<(), Error>>;

struct Job {
    request: ModelRequest,
    output: Output,
    end: End,
    retry: Retry,
    limits: Limits,
}

struct Provider {
    plan: Option<Arc<PreparedProvider>>,
    protocol: ModelProtocol,
    target: Url,
    credential: Arc<Resolve>,
    host: Rc<TokioHost>,
}

/// A streaming HTTP provider with an asynchronous credential.
/// System certificates are read once per process and shared with other SDK clients.
/// Restart the process to pick up changes to the system trust store.
/// Give the complete endpoint URL, including its path. Redirects are disabled.
/// By default there is no SDK deadline for connection, response headers, or a
/// whole attempt. The system TCP timeout still applies. The first SSE bytes
/// after the headers and later progress have a 300 s idle deadline. A consumer
/// pause counts toward both the idle and attempt deadlines, including while
/// previously received events await delivery. Expiry discards undelivered events.
/// Usage already decoded before expiry remains in the attempt's partial bill.
///
/// Requests and responses are limited to 32 MiB each. Error bodies are read up to 1 MiB.
/// A stream allows 100,000 chunks, 100,000 events and 1,048,576 chars per event.
///
/// The agent stream carries text, completed tool calls, usage updates and endings.
/// It omits reasoning, image and other extension blocks, partial tool arguments,
/// raw protocol events.
#[derive(Clone)]
pub struct HttpModel {
    plan: Option<Arc<PreparedProvider>>,
    jobs: mpsc::UnboundedSender<Job>,
    retry: Retry,
    limits: Limits,
}

impl HttpModel {
    /// Use an expiring credential shared with other model instances.
    pub fn with_credentials<S: super::CredentialSource>(
        protocol: ModelProtocol,
        endpoint: &str,
        credentials: Arc<super::Credentials<S>>,
    ) -> Result<Self, Error> {
        Self::for_protocol(protocol, endpoint, move || {
            let source = Arc::clone(&credentials);
            async move { source.resolve().await }
        })
    }

    /// Create an OpenAI Responses provider using the complete endpoint URL.
    #[cfg(feature = "wire-responses")]
    pub fn new<F, Fut>(endpoint: &str, credential: F) -> Result<Self, Error>
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<String, Error>> + Send + 'static,
    {
        Self::for_protocol(ModelProtocol::Responses, endpoint, credential)
    }

    /// Create a provider for an HTTPS endpoint or a local loopback test server.
    /// The credential is resolved once per call, including all its retries.
    pub fn for_protocol<F, Fut>(protocol: ModelProtocol, endpoint: &str, credential: F) -> Result<Self, Error>
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<String, Error>> + Send + 'static,
    {
        Self::connect(protocol, validate(protocol, endpoint)?, None, credential)
    }

    /// Connect a named provider with its official base URL by default.
    /// Credentials are resolved once per logical call, including retries.
    pub fn named<F, Fut>(config: ProviderConfig, credential: F) -> Result<Self, Error>
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<String, Error>> + Send + 'static,
    {
        #[cfg(feature = "wire-responses")]
        if matches!(&config.dialect, Dialect::Codex(_)) {
            return Err(Error::config("A Codex provider requires HttpModel::codex"));
        }
        let endpoint = named_target(&config)?;
        let plan = Arc::new(config.prepare()?);
        Self::connect(plan.protocol(), endpoint, Some(plan), credential)
    }

    /// List the advertised generation models. Empty for a raw endpoint.
    pub fn catalog(&self) -> &[ModelInfo] {
        self.plan.as_ref().map_or(&[], |plan| plan.catalog())
    }

    /// Read the catalog entry and effective limits for a named provider.
    /// A raw endpoint carries no named catalog.
    pub fn resolve_model(&self, id: &str) -> Result<ResolvedModel, Error> {
        self.plan
            .as_ref()
            .ok_or_else(|| Error::config("A named provider is required to resolve model metadata"))?
            .resolve_model(id)
    }

    fn connect<F, Fut, C: Into<Material> + Send + 'static>(
        protocol: ModelProtocol,
        target: Url,
        plan: Option<Arc<PreparedProvider>>,
        credential: F,
    ) -> Result<Self, Error>
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<C, Error>> + Send + 'static,
    {
        let credential: Arc<Resolve> = Arc::new(move || {
            let pending = credential();
            Box::pin(async move { pending.await.map(Into::into) })
        });
        let settings = plan.clone();
        let client = crate::client::new().map_err(|_| Error::host("Unable to initialize the HTTP client"))?;
        let runtime = Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| Error::host(error.to_string()))?;
        let (jobs, receiver) = mpsc::unbounded_channel();
        std::thread::Builder::new()
            .name("sdk-http-model".into())
            .spawn(move || {
                let provider = Rc::new(Provider {
                    protocol,
                    plan: settings,
                    target,
                    credential,
                    host: Rc::new(TokioHost::from_client(client)),
                });
                let tasks = LocalSet::new();
                tasks.block_on(&runtime, serve(provider, receiver));
                runtime.block_on(tasks);
            })
            .map_err(|error| Error::host(error.to_string()))?;
        Ok(Self {
            plan,
            jobs,
            retry: Retry::default(),
            limits: Limits::default(),
        })
    }

    /// Bound connect, TLS, upload and time to response headers together on each send.
    pub fn with_head_timeout(mut self, timeout: Duration) -> Self {
        self.limits.head = Some(timeout);
        self
    }

    /// Bound each HTTP attempt through the end of its response, excluding credential and backoff.
    pub fn with_attempt_timeout(mut self, timeout: Duration) -> Self {
        self.limits.attempt_ms = Some(u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX));
        self
    }

    /// Configure response bytes, idle timeout, chunks, events and event size.
    pub fn with_stream_limits(mut self, limits: SseLimits) -> Self {
        self.limits.stream = limits;
        self
    }

    /// Limit bytes in the serialized request and the captured body of a failed response.
    pub fn with_body_limits(mut self, request_bytes: usize, error_bytes: usize) -> Self {
        self.limits.body = Some((request_bytes, error_bytes));
        self
    }

    /// Apply retry policy to new calls without changing the shared transport.
    pub fn with_retry(mut self, retry: Retry) -> Self {
        self.retry = retry;
        self
    }
}

fn named_target(config: &ProviderConfig) -> Result<Url, Error> {
    let target = Url::parse(&config.endpoint()).map_err(|_| Error::config("Invalid URL"))?;
    let local = matches!(target.host_str(), Some("127.0.0.1" | "[::1]"));
    crate::core::provider_http::policy::validate_root(
        !target.username().is_empty() || target.password().is_some(),
        target.query().is_some() || target.fragment().is_some(),
        &format!("{}:", target.scheme()),
        local || config.allow_insecure_http,
    )
    .map_err(Error::config)?;
    Ok(target)
}

fn validate(protocol: ModelProtocol, endpoint: &str) -> Result<Url, Error> {
    let label = match protocol {
        #[cfg(feature = "wire-responses")]
        ModelProtocol::Responses => "Responses",
        #[cfg(feature = "wire-openai-chat-completions")]
        ModelProtocol::ChatCompletions => "Chat Completions",
        #[cfg(feature = "wire-anthropic-messages")]
        ModelProtocol::AnthropicMessages => "Anthropic Messages",
        #[cfg(feature = "wire-gemini-interactions")]
        ModelProtocol::GeminiInteractions => "Gemini Interactions",
        _ => "HTTP model",
    };
    let invalid = || Error::config(format!("{label} requires an HTTPS endpoint or loopback HTTP"));
    let target = Url::parse(endpoint).map_err(|_| invalid())?;
    let local = matches!(target.host_str(), Some("127.0.0.1" | "[::1]"));
    if !target.username().is_empty() || target.password().is_some() || target.fragment().is_some() {
        return Err(invalid());
    }
    match target.scheme() {
        "https" => Ok(target),
        "http" if local => Ok(target),
        _ => Err(invalid()),
    }
}

impl Model for HttpModel {
    fn stream(&self, request: ModelRequest) -> ModelStream {
        let (output, mut input) = mpsc::channel(1);
        let (end, mut terminal) = oneshot::channel();
        let cancel = request.cancel.clone();
        let mut rows = Vec::new().into_iter();
        let job = Job {
            request,
            output,
            end,
            retry: self.retry.clone(),
            limits: self.limits.clone(),
        };
        let mut pending = Some((self.jobs.clone(), job));
        let mut consumed: Option<oneshot::Sender<()>> = None;
        let mut done = false;
        call::model_stream(move |cx| {
            if done {
                return Poll::Ready(None);
            }
            if let Some((jobs, job)) = pending.take() {
                let _ = jobs.send(job);
            }
            // A terminal receipt retires all pending delivery tickets.
            if let Poll::Ready(result) = Pin::new(&mut terminal).poll(cx) {
                done = true;
                let status = result.unwrap_or_else(|_| Err(Error::host("HTTP provider worker stopped")));
                return Poll::Ready(status.err().map(Err));
            }
            if cancel.reason().is_some() {
                return Poll::Pending;
            }
            if let Some(chunk) = rows.next() {
                return Poll::Ready(Some(Ok(chunk)));
            }
            if let Some(previous) = consumed.take() {
                let _ = previous.send(());
            }
            match input.poll_recv(cx) {
                Poll::Ready(Some((batch, ack))) => {
                    consumed = Some(ack);
                    rows = batch.into_iter();
                    let first = rows.next().ok_or_else(|| Error::host("Empty HTTP delivery"));
                    Poll::Ready(Some(first))
                }
                // The sender can disappear just before the worker posts its result.
                _ => Poll::Pending,
            }
        })
    }
}

async fn serve(provider: Rc<Provider>, mut jobs: mpsc::UnboundedReceiver<Job>) {
    while let Some(job) = jobs.recv().await {
        let provider = provider.clone();
        tokio::task::spawn_local(async move {
            let Job {
                request,
                output,
                end,
                retry,
                limits,
            } = job;
            let cancel = request.cancel.clone();
            let result = tokio::select! {
                _ = output.closed() => return,
                answer = call::Exchange::until_cancelled(
                    &cancel, provider.run(request, &output, (retry, limits))
                ) => answer,
            };
            let _ = end.send(result);
        });
    }
}

impl Provider {
    async fn run(&self, request: ModelRequest, output: &Output, (retry, limits): (Retry, Limits)) -> Result<(), Error> {
        let target = &self.target;
        let url = target.to_string();
        let origin = target.origin().ascii_serialization();
        let mut call = match self.plan.as_ref() {
            Some(plan) => ProviderCall::named(plan, request, url, origin),
            None => ProviderCall::model(self.protocol, request, url, origin),
        }?
        .retry(retry)
        .limits(limits.stream, limits.attempt_ms);
        if let Some((request, error)) = limits.body {
            call = call.body_limits(request, error);
        }
        let mut exchange = call.start(self.clock());
        let mut effects = effects::Effects::new(self.host.clone(), limits.head);
        loop {
            let packet = exchange.poll().map_err(invalid)?;
            for action in packet.actions {
                effects.issue(action, self, output).await?;
            }
            if let Some(result) = packet.result {
                return result.map_err(|failure| effects.failure(failure));
            }
            effects.resume(&mut exchange).await?;
        }
    }

    fn clock(&self) -> crate::core::io::bridge::SyncEffects {
        let now = self.host.clone();
        let monotonic = self.host.clone();
        let random = self.host.clone();
        let log = self.host.clone();
        crate::core::io::bridge::SyncEffects {
            now: Box::new(move || now.now_ms()),
            monotonic: Box::new(move || monotonic.monotonic_ms()),
            random: Box::new(move |bytes| random.random_bytes(bytes)),
            log: Box::new(move |level, message| log.log(level, message)),
        }
    }
}

fn invalid(error: call::InvalidReceipt) -> Error {
    Error::host(error.to_string())
}
