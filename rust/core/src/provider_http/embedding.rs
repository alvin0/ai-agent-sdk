//! Embedding adapters use the same catalog, JSON decoder, limits, and provider policy as generation.
mod batch;
use super::{
    PreparedBody, Request,
    call::{CallFailure, Target},
    policy,
    session::Session,
};
use crate::provider_openai::embedding as openai;
use crate::{
    embedding::{engine::ProviderError, errors},
    io::{AbortSignal, Host},
    provider_family::constants::GEMINI_BASE_URL,
    provider_openai::constants::OPENAI_BASE_URL,
};
pub use batch::{Batch, Reply, Row, Tokens};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Provider-specific options for an embedding adapter.
#[derive(Clone, Copy)]
pub enum Service {
    /// OpenAI embeddings, including compatible endpoints.
    OpenAi,
    /// Gemini batchEmbedContents.
    Gemini,
}

/// Immutable connection facts. Constructors use official URLs, no user headers,
/// a 32 MiB byte budget per direction and no per-attempt deadline.
#[derive(Clone)]
pub struct EmbeddingEndpoint {
    /// Selected protocol.
    pub service: Service,
    /// Override the official API root.
    pub base_url: Option<String>,
    /// Permit HTTP outside loopback. Off by default.
    pub allow_insecure_http: bool,
    /// Extra public endpoint headers. Reserved header names are rejected.
    pub headers: BTreeMap<String, String>,
    /// Optional OpenAI organization.
    pub organization: Option<String>,
    /// Optional OpenAI project.
    pub project: Option<String>,
    /// Optional per-attempt deadline in milliseconds.
    pub timeout_ms: Option<u64>,
    /// Maximum encoded body size in bytes.
    pub max_request_bytes: u32,
    /// Maximum decoded HTTP response size in bytes.
    pub max_response_bytes: u32,
    /// Maximum reads in a successful response. Defaults to 100,000.
    pub max_response_chunks: u32,
    /// Maximum bytes of error detail. Defaults to 1 MiB.
    pub max_error_bytes: u32,
    /// Advisory model catalog. Empty uses provider defaults.
    pub models: Vec<EmbeddingSpec>,
}

/// Catalog declaration. An omitted property conveys no capability.
#[derive(Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddingSpec {
    /// Provider model identifier.
    pub id: String,
    /// Allowed output widths, if explicitly supported.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dimensions: Option<Vec<u32>>,
    /// Native width, used by Gemini for postprocessing shorter vectors.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_dimensions: Option<u32>,
    /// Name of the wire parameter carrying the purpose, if supported.
    #[serde(skip)]
    pub purpose_parameter: Option<String>,
}

impl EmbeddingEndpoint {
    /// Use Gemini's default text embedding model metadata.
    pub fn gemini() -> Self {
        Self {
            service: Service::Gemini,
            ..Self::openai()
        }
    }

    /// Use OpenAI with an empty advisory catalog.
    pub fn openai() -> Self {
        Self {
            service: Service::OpenAi,
            base_url: None,
            allow_insecure_http: false,
            headers: BTreeMap::new(),
            organization: None,
            project: None,
            timeout_ms: None,
            models: Vec::new(),
            max_request_bytes: policy::MAX_REQUEST_BYTES,
            max_error_bytes: policy::MAX_ERROR_BYTES,
            max_response_bytes: policy::MAX_REQUEST_BYTES,
            max_response_chunks: 100_000,
        }
    }

    /// Official provider API root before overrides.
    pub fn default_root(&self) -> &'static str {
        match self.service {
            Service::OpenAi => OPENAI_BASE_URL,
            Service::Gemini => GEMINI_BASE_URL,
        }
    }

    /// Route used for accounting.
    pub fn provider(&self) -> &'static str {
        match self.service {
            Service::OpenAi => "openai",
            Service::Gemini => "gemini-embedding",
        }
    }

    /// Admit public headers and freeze a validated API root.
    pub fn connect(self, root: String, origin: String) -> Result<Connection, ProviderError> {
        let mut account = serde_json::Map::new();
        if matches!(self.service, Service::OpenAi) {
            if let Some(org) = &self.organization {
                account.insert("openai-organization".into(), json!(org));
            }
            if let Some(project) = &self.project {
                account.insert("openai-project".into(), json!(project));
            }
        }
        let layers = [
            (
                "transport",
                json!({"content-type":"application/json","accept":"application/json"}),
            ),
            ("sdk-attribution", json!({"user-agent":crate::leaf::user_agent()})),
            ("endpoint", Value::Object(account)),
            ("endpoint", json!(self.headers)),
        ];
        let headers = policy::headers::public_layers(layers).map_err(policy::Fault::embedding)?;
        Ok(Connection {
            root,
            origin,
            endpoint: self,
            headers: headers.into_iter().collect(),
        })
    }
}

/// Prepared connection. Secrets are provided only for the duration of a physical send.
pub struct Connection {
    root: String,
    origin: String,
    endpoint: EmbeddingEndpoint,
    headers: Vec<(String, String)>,
}

impl Connection {
    async fn request(&self, host: &impl Host, signal: &AbortSignal, key: &str) -> Result<Request, ProviderError> {
        let options = &self.endpoint;
        let mut headers = self.headers.clone();
        let name = match options.service {
            Service::OpenAi => {
                let value = openai::credential(&json!(key)).map_err(policy::Fault::embedding)?;
                headers.push(("authorization".into(), value.as_str().unwrap_or_default().into()));
                "OpenAI"
            }
            Service::Gemini => {
                let value = crate::provider_gemini::credential(host, signal, &json!({"value":key}))
                    .await
                    .map_err(failure)?;
                let key = value.get("x-goog-api-key").and_then(Value::as_str).unwrap_or_default();
                headers.push(("x-goog-api-key".into(), key.into()));
                "Gemini"
            }
        };
        let size = |value| usize::try_from(value).unwrap_or(usize::MAX);
        let mut request = Request::portable(name.to_owned(), options.provider().into(), headers);
        request.json = true;
        request.request_timeout_ms = options.timeout_ms;
        request.max_request_bytes = size(options.max_request_bytes);
        request.max_error_body_bytes = size(options.max_error_bytes);
        request.limits.max_response_bytes = size(options.max_response_bytes);
        request.limits.max_response_chunks = size(options.max_response_chunks);
        Ok(request)
    }

    /// Run one physical send. The embedding engine owns retry, backoff and accounting.
    pub async fn send(&self, host: &impl Host, batch: Batch, key: &str) -> Result<Reply, ProviderError> {
        let signal = AbortSignal::default();
        let mut request = self.request(host, &signal, key).await?;
        request.model = batch.model.clone();
        let prepared = batch.prepare(&self.endpoint).map_err(policy::Fault::embedding)?;
        let target = Target {
            url: policy::append_path(&self.root, &prepared.path),
            origin: self.origin.clone(),
            headers: Vec::new(),
            credential: None,
        };
        let body = PreparedBody::encoded(prepared.encoded);
        let response = Session::new(host, request, Some(body))
            .target(Some(&target))
            .run(&signal, async |_, _| Ok(()))
            .await
            .map_err(|error| {
                let mut error = failure(error);
                if !key.is_empty() {
                    error.message = error.message.replace(key, "[REDACTED]");
                }
                error
            })?;
        prepared.decoder.decode(response)
    }
}

fn failure(error: Value) -> ProviderError {
    let failure = CallFailure::from(error);
    let mut error = ProviderError::new(failure.code, failure.message);
    error.status = failure.status;
    error.retryable = failure.retryable;
    error.retry_after_ms = failure.retry_after.map(|time| time.as_secs_f64() * 1000.0);
    error
}
