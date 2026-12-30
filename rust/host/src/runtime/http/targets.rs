//! Credentials and connections use only admitted provider endpoints.
use super::{Error, ModelProtocol, ProviderConfig, Url};
pub(super) fn named_target(config: &ProviderConfig) -> Result<Url, Error> {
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

pub(super) fn validate(protocol: ModelProtocol, endpoint: &str) -> Result<Url, Error> {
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
    validated(label, endpoint)
}

pub(super) fn validated(label: &str, endpoint: &str) -> Result<Url, Error> {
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
