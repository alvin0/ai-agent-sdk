//! A reusable Responses model backed by the SDK's Tokio HTTP client.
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
use std::{future::Future, pin::Pin, rc::Rc, sync::Arc, task::Poll};
use tokio::{runtime::Builder, sync::mpsc, task::LocalSet};

/// Limits for retrying a provider request before it commits output.
pub use crate::core::provider_http::call::Retry;

type Resolve = dyn Fn() -> Pin<Box<dyn Future<Output = Result<String, Error>> + Send>> + Send + Sync;
type Output = mpsc::Sender<Result<StreamChunk, Error>>;

struct Job {
    request: ModelRequest,
    output: Output,
    retry: Retry,
}

struct Provider {
    url: String,
    origin: String,
    credential: Arc<Resolve>,
    host: Rc<TokioHost>,
}

/// A streaming OpenAI Responses provider with an asynchronous bearer credential.
/// Give the complete endpoint URL, including its path. Redirects are disabled.
#[derive(Clone)]
pub struct ResponsesModel {
    jobs: mpsc::UnboundedSender<Job>,
    retry: Retry,
}

impl ResponsesModel {
    /// Create a provider for an HTTPS endpoint or a local loopback test server.
    /// The credential is resolved once per call, including all its retries.
    pub fn new<F, Fut>(endpoint: &str, credential: F) -> Result<Self, Error>
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<String, Error>> + Send + 'static,
    {
        let target = validate(endpoint)?;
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
            .name("sdk-responses".into())
            .spawn(move || {
                let provider = Rc::new(Provider {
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
        })
    }

    /// Apply retry policy to new calls without changing the shared transport.
    pub fn with_retry(mut self, retry: Retry) -> Self {
        self.retry = retry;
        self
    }
}

fn validate(endpoint: &str) -> Result<Url, Error> {
    let invalid = || Error::config("Responses requires an HTTPS endpoint or loopback HTTP");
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

impl Model for ResponsesModel {
    fn stream(&self, request: ModelRequest) -> ModelStream {
        let (output, mut input) = mpsc::channel(1);
        let jobs = self.jobs.clone();
        let mut pending = Some(Job {
            request,
            output,
            retry: self.retry.clone(),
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
            let Job { request, output, retry } = job;
            let cancel = request.cancel.clone();
            let result = tokio::select! {
                biased;
                _ = output.closed() => return,
                reason = cancel.cancelled() => Err(Error::Cancelled { reason: reason.into() }),
                answer = provider.run(request, retry, &output) => answer,
            };
            if let Err(error) = result {
                let _ = output.send(Err(error)).await;
            }
        });
    }
}

impl Provider {
    async fn run(&self, request: ModelRequest, retry: Retry, output: &Output) -> Result<(), Error> {
        let call = ProviderCall::responses(request, self.url.clone(), self.origin.clone())?.retry(retry);
        let mut exchange = call.start(self.clock());
        let mut effects = effects::Effects::new(self.host.clone());
        loop {
            let packet = exchange.poll().map_err(invalid)?;
            for action in packet.actions {
                effects.issue(action, self, output).await?;
            }
            if let Some(result) = packet.result {
                return result.map_err(|failure| Error::Model {
                    code: failure.code,
                    status: failure.status,
                    message: "Responses request failed".into(),
                    retry_after: None,
                    retryable: false,
                });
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
