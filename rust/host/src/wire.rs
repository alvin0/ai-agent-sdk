//! Standalone wire codecs for custom transports and recorded server-sent events.
//! Enable `provider-http-codecs`. No HTTP client, credentials or Tokio runtime are required.
pub use crate::core::wire::offline::*;

/// OpenAI Chat Completions and compatible endpoints.
pub mod chat {
    pub use crate::core::wire::offline::chat::*;
    use std::time::SystemTime;

    /// Decode an HTTP failure at a supplied time, showing only the request origin in fallback messages.
    pub fn http_error(failure: &ChatCompletionsHttpFailure, now: SystemTime) -> serde_json::Result<HttpError> {
        let origin = failure.url.as_ref().map(|url| {
            reqwest::Url::parse(url).map_or_else(|_| "the endpoint".into(), |url| url.origin().ascii_serialization())
        });
        http_error_with_origin(failure, now, origin.as_deref())
    }
}
