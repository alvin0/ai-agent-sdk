//! A custom JSON/SSE dialect shares the normal exchange and cancellation path.
use super::{Error, HttpModel, ModelProtocol, SseLimits, targets};
use crate::core::provider_http::call::Credential;
pub use crate::core::provider_http::protocol::{SseEvent, WireProtocol, WireRequest, WireTranslator};
use std::sync::Arc;

pub(super) enum Protocol {
    Known(ModelProtocol),
    Custom(Arc<dyn WireProtocol>, Option<Credential>),
}
impl Protocol {
    pub(super) fn stream_defaults(&self, model: &str) -> SseLimits {
        match self {
            Self::Known(protocol) => protocol.stream_defaults(model),
            Self::Custom(..) => SseLimits::default(),
        }
    }
}
impl HttpModel {
    /// Register a credential-free JSON/SSE protocol at a full HTTPS endpoint.
    /// Plain HTTP is allowed only on loopback. Decoding is demand driven.
    pub fn custom(endpoint: &str, protocol: impl WireProtocol) -> Result<Self, Error> {
        let target = targets::validated("HTTP model", endpoint)?;
        Self::launch(
            Protocol::Custom(Arc::new(protocol), None),
            (target, super::system_client()?),
            None,
            || async { Ok(String::new()) },
        )
    }

    /// Register a custom protocol with per-call bearer authentication.
    /// The credential remains in the host, separate from serialization and decoding.
    pub fn custom_bearer<F, Fut>(endpoint: &str, protocol: impl WireProtocol, credential: F) -> Result<Self, Error>
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<String, Error>> + Send + 'static,
    {
        let target = targets::validated("HTTP model", endpoint)?;
        let auth = Some(Credential::Bearer);
        Self::launch(
            Protocol::Custom(Arc::new(protocol), auth),
            (target, super::system_client()?),
            None,
            credential,
        )
    }
}
