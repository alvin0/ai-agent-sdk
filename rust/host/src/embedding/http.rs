//! Native HTTP adapter for a physical embedding batch.
use super::{BatchResult, Counters, EmbeddingBatch, EmbeddingError, EmbeddingProvider, ProviderError, Vector};
use crate::client::worker::{self, Worker};
pub use crate::core::provider_http::embedding::{EmbeddingEndpoint, EmbeddingSpec, Service};
use crate::{
    TokioHost,
    core::{
        embedding::errors,
        provider_http::{
            embedding::{Batch, Connection, Reply},
            policy,
        },
    },
};
use reqwest::Url;
use std::{future::Future, pin::Pin, sync::Arc};

type Credential = Pin<Box<dyn Future<Output = Result<String, ProviderError>> + Send>>;
type Resolve = dyn Fn() -> Credential + Send + Sync;

/// An OpenAI or Gemini embedding provider. Clones share connection policy and credential source.
#[derive(Clone)]
pub struct HttpEmbedding {
    connection: Worker<Endpoint>,
    resolve: Arc<Resolve>,
}

/// One embedding attempt with the provider's correlation identifier, when supplied.
pub struct HttpReply {
    /// Response order and logical indexes are both preserved.
    pub batch: BatchResult,
    /// Request id reported in the response headers.
    pub provider_request_id: Option<String>,
}

impl HttpEmbedding {
    /// Validate the URL and public headers before touching the credential.
    /// Resolve once per logical model call or direct send. Redirects are disabled.
    pub fn new<F, Fut>(options: EmbeddingEndpoint, resolve: F) -> Result<Self, EmbeddingError>
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<String, ProviderError>> + Send + 'static,
    {
        let url = Url::parse(options.base_url.as_deref().unwrap_or_else(|| options.default_root()))
            .map_err(|_| EmbeddingError::Configuration("Invalid URL".into()))?;
        let local = matches!(url.host_str(), Some("127.0.0.1" | "[::1]"));
        policy::validate_root(
            !url.username().is_empty() || url.password().is_some(),
            url.query().is_some() || url.fragment().is_some(),
            &format!("{}:", url.scheme()),
            local || options.allow_insecure_http,
        )
        .map_err(|message| EmbeddingError::Configuration(message.into()))?;
        let connection = options
            .connect(url.to_string(), url.origin().ascii_serialization())
            .map_err(EmbeddingError::Provider)?;
        let connection =
            Worker::new("sdk-embedding", Endpoint(connection)).map_err(|_| EmbeddingError::Provider(unavailable()))?;
        Ok(Self {
            connection,
            resolve: Arc::new(move || Box::pin(resolve())),
        })
    }

    /// Send a single batch. Use an embedding model for batching, retries and cache access.
    pub async fn send(&self, batch: EmbeddingBatch) -> Result<HttpReply, ProviderError> {
        let cancel = batch.cancel;
        let batch = Batch {
            model: batch.model.to_string(),
            dimensions: batch.dimensions,
            truncation: batch.truncation,
            purpose: batch.purpose,
            items: batch.items.into_iter().map(|item| (item.index, item.text)).collect(),
        };
        tokio::select! {
            biased;
            _=cancel.cancelled()=>Err(ProviderError::new(errors::ABORTED,"Embedding request aborted")),
            result=self.dispatch(batch)=>result.map(Into::into),
        }
    }

    async fn dispatch(&self, batch: Batch) -> Result<Reply, ProviderError> {
        let key = (self.resolve)().await?;
        self.connection.send((batch, key)).await.ok_or_else(unavailable)?
    }
}

struct Endpoint(Connection);
impl worker::Service for Endpoint {
    type Input = (Batch, String);
    type Output = Result<Reply, ProviderError>;
    async fn send(&self, host: &TokioHost, (batch, key): Self::Input) -> Self::Output {
        self.0.send(host, batch, &key).await
    }
}

fn unavailable() -> ProviderError {
    ProviderError::new("NETWORK", "Embedding HTTP host unavailable")
}

impl EmbeddingProvider for HttpEmbedding {
    async fn prepare(self: Arc<Self>) -> Result<Arc<Self>, ProviderError> {
        let key = (self.resolve)().await?;
        Ok(Arc::new(Self {
            connection: self.connection.clone(),
            resolve: Arc::new(move || Box::pin(std::future::ready(Ok(key.clone())))),
        }))
    }

    async fn embed_batch(&self, batch: EmbeddingBatch) -> Result<BatchResult, ProviderError> {
        self.send(batch).await.map(|reply| reply.batch)
    }
}

impl From<Reply> for HttpReply {
    fn from(reply: Reply) -> Self {
        let vectors = reply
            .vectors
            .into_iter()
            .map(|row| Vector::new(row.index, row.values))
            .collect();
        let usage = reply.usage.map(|usage| Counters {
            input_tokens: usage.input_tokens,
            total_tokens: usage.total_tokens,
        });
        Self {
            provider_request_id: reply.provider_request_id,
            batch: BatchResult {
                vectors,
                usage,
                warnings: Vec::new(),
            },
        }
    }
}
