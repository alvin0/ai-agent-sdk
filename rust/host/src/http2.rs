//! Connection pooling for providers and HTTP clients. Requires the host `http2` feature.
pub use crate::core::{io::HttpRequest, node::Http2Settings};
use crate::{Error, core::io::HostError};
mod pool;
use reqwest::Certificate;
use std::sync::Arc;
use std::time::Duration;

/// Reusable HTTP client. Drop the last handle to release the pool. Redirects are
/// disabled. HTTPS negotiates HTTP/2 or HTTP/1.1 by default, using system roots.
#[derive(Clone)]
pub struct Http2Client {
    pool: Arc<pool::Pool>,
    pub(crate) timeout: Duration,
}

/// A streaming HTTP response. Drop it to stop reading and release the stream.
#[non_exhaustive]
pub struct Http2Response {
    /// HTTP status including any error response.
    pub status: u16,
    /// Lowercase names, preserving repeated fields.
    pub headers: Vec<(String, String)>,
    body: Option<reqwest::Response>,
    timeout: Duration,
}

impl Http2Client {
    /// Build a private connection pool with the supplied budgets.
    pub fn new(settings: Http2Settings) -> Result<Self, Error> {
        Self::connect(settings, None)
    }

    /// Trust this PEM bundle instead of the system roots. Empty or invalid bundles are rejected.
    pub fn with_ca_bundle(settings: Http2Settings, pem: &[u8]) -> Result<Self, Error> {
        let roots = Certificate::from_pem_bundle(pem).map_err(|_| Error::config("Invalid CA bundle"))?;
        if roots.is_empty() {
            return Err(Error::config("Invalid CA bundle"));
        }
        Self::connect(settings, Some(roots))
    }

    fn connect(settings: Http2Settings, roots: Option<Vec<Certificate>>) -> Result<Self, Error> {
        settings.validate().map_err(Error::config)?;
        let pool = pool::Pool::new(settings, roots).map_err(transport)?;
        Ok(Self {
            pool: Arc::new(pool),
            timeout: settings.body_timeout,
        })
    }

    pub(crate) async fn exchange(
        &self,
        request: HttpRequest,
    ) -> Result<crate::core::io::HttpResponse<Option<reqwest::Response>>, HostError> {
        self.pool.exchange(request).await
    }

    /// Issue one request. A non-success status is a response. Dropping the future cancels a pending send.
    pub async fn send(&self, request: HttpRequest) -> Result<Http2Response, Error> {
        let response = self.exchange(request).await.map_err(transport)?;
        Ok(Http2Response {
            status: response.status,
            headers: response.headers,
            body: response.body,
            timeout: self.timeout,
        })
    }
}

impl Http2Response {
    /// Wait up to the body timeout for the next bytes. Time spent outside the read does not count.
    pub async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, Error> {
        let Some(response) = &mut self.body else {
            return Ok(None);
        };
        let result = match tokio::time::timeout(self.timeout, response.chunk()).await {
            Ok(Ok(chunk)) => Ok(chunk.map(|bytes| bytes.to_vec())),
            Ok(Err(error)) => Err(transport(crate::network_error(error))),
            Err(_) => Err(transport(HostError::Timeout)),
        };
        if !matches!(result, Ok(Some(_))) {
            self.body = None;
        }
        result
    }
}

fn transport(error: HostError) -> Error {
    let code = if matches!(error, HostError::Timeout) {
        "TIMEOUT"
    } else {
        "TRANSPORT"
    };
    Error::model(code, error.to_string())
}
