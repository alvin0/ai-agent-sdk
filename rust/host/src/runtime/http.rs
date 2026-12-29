//! A reusable streaming model backed by the SDK's Tokio HTTP client.
//! Local exchanges share one I/O thread per provider. A bounded channel
//! carries typed output to sessions on any executor.
mod effects;

use crate::{
    Error, Model, ModelRequest, ModelStream, TokioHost,
    core::{
        io::Host,
        model::StreamChunk,
        provider_http::call::{self, ProviderCall},
    },
};
use reqwest::{Client, Url, redirect::Policy};
use std::{future::Future, pin::Pin, rc::Rc, sync::Arc, task::Poll, time::Duration};
use tokio::{runtime::Builder, sync::mpsc, task::LocalSet};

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

type Resolve = dyn Fn() -> Pin<Box<dyn Future<Output = Result<String, Error>> + Send>> + Send + Sync;
type Output = mpsc::Sender<Result<StreamChunk, Error>>;

struct Job {
    request: ModelRequest,
    output: Output,
    retry: Retry,
    limits: Limits,
}

struct Provider {
    protocol: ModelProtocol,
    url: String,
    origin: String,
    credential: Arc<Resolve>,
    host: Rc<TokioHost>,
}

/// A streaming HTTP provider with an asynchronous credential.
/// Give the complete endpoint URL, including its path. Redirects are disabled.
/// By default there is no SDK deadline for connection, response headers, or a
/// whole attempt. The system TCP timeout still applies. The first SSE bytes
/// after the headers and later progress have a 300 s idle deadline. Requests
/// and responses are each limited to 32 MiB. Error bodies are read up to 1 MiB.
/// A stream allows 100,000 chunks, 100,000 events and 1,048,576 chars per event.
///
/// The agent stream carries text, completed tool calls, final usage and endings.
/// It omits reasoning, image and other extension blocks, partial tool arguments,
/// raw protocol events and intermediate usage updates.
#[derive(Clone)]
pub struct HttpModel {
    jobs: mpsc::UnboundedSender<Job>,
    retry: Retry,
    limits: Limits,
}

impl HttpModel {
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
        let target = validate(protocol, endpoint)?;
        let client = Client::builder()
            .redirect(Policy::none())
            .build()
            .map_err(|_| Error::host("Unable to initialize the HTTP client"))?;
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
                    origin: target.origin().ascii_serialization(),
                    url: target.into(),
                    credential: Arc::new(move || Box::pin(credential())),
                    host: Rc::new(TokioHost::from_client(client)),
                });
                let tasks = LocalSet::new();
                tasks.block_on(&runtime, serve(provider, receiver));
                runtime.block_on(tasks);
            })
            .map_err(|error| Error::host(error.to_string()))?;
        Ok(Self {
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
        let jobs = self.jobs.clone();
        let mut pending = Some(Job {
            request,
            output,
            retry: self.retry.clone(),
            limits: self.limits.clone(),
        });
        call::model_stream(move |cx| {
            if let Some(job) = pending.take()
                && jobs.send(job).is_err()
            {
                return Poll::Ready(Some(Err(Error::host("HTTP provider worker stopped"))));
            }
            input.poll_recv(cx)
        })
    }
}

async fn serve(provider: Rc<Provider>, mut jobs: mpsc::UnboundedReceiver<Job>) {
    while let Some(job) = jobs.recv().await {
        let provider = provider.clone();
        tokio::task::spawn_local(async move {
            let cancel = job.request.cancel.clone();
            let output = job.output.clone();
            let result = tokio::select! {
                biased;
                _ = output.closed() => return,
                reason = cancel.cancelled() => Err(Error::Cancelled { reason: reason.into() }),
                answer = provider.run(job) => answer,
            };
            if let Err(error) = result {
                let _ = output.send(Err(error)).await;
            }
        });
    }
}

impl Provider {
    async fn run(&self, job: Job) -> Result<(), Error> {
        let Job {
            request,
            output,
            retry,
            limits,
        } = job;
        let mut call = ProviderCall::model(self.protocol, request, self.url.clone(), self.origin.clone())?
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
                effects.issue(action, self, &output).await?;
            }
            if let Some(result) = packet.result {
                return result.map_err(|failure| effects.failure(failure));
            }
            let (ticket, receipt) = effects.next().await?;
            exchange.complete(ticket, receipt).map_err(invalid)?;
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
