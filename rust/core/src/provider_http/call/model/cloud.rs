//! Antigravity uses Cloud Code project and session facts in its request body.
use super::{Credential, Encoding, Error, ModelRequest, ProviderCall, protocol_request};
use crate::{
    io::Host,
    provider_antigravity::{self, constants, login::AntigravityOptions},
};
use serde_json::json;

/// Request configuration for Cloud Code. Connect with an Antigravity login.
#[derive(Clone, Default)]
pub struct Antigravity {
    /// Advisory model catalog. Empty by default.
    pub models: Vec<super::named::CatalogModel>,
    /// Optional context capacity, in tokens.
    pub default_context_window: Option<u32>,
    /// Default output budget in tokens, if the model and request omit one.
    pub default_max_tokens: Option<u32>,
    /// Override the conversation id. Defaults to the session's stable id, or a
    /// fresh UUID on direct requests outside a session.
    pub session_id: Option<String>,
}

impl Antigravity {
    /// Capture the same trusted root as OAuth project discovery. Defaults to Cloud Code.
    pub fn configure(self, options: &AntigravityOptions) -> Result<super::named::ProviderConfig, Error> {
        let mut config = super::named::ProviderConfig::new(super::named::Dialect::Antigravity {
            session_id: self.session_id,
            user_agent: options
                .user_agent
                .clone()
                .unwrap_or_else(|| constants::USER_AGENT.into()),
        });
        config.base_url = Some(
            provider_antigravity::generation_root(options)
                .map_err(crate::provider_http::policy::Fault::configuration)?,
        );
        config.allow_insecure_http = options.allow_insecure_http;
        config.models = self.models;
        config.default_context_window = self.default_context_window;
        config.default_max_tokens = self.default_max_tokens;
        Ok(config)
    }
}

impl ProviderCall {
    /// Encode the project envelope exactly once. Access tokens stay in the host.
    pub fn antigravity(
        settings: &super::named::PreparedProvider,
        mut request: ModelRequest,
        destination: (String, String),
        (host, project): (&impl Host, &str),
    ) -> Result<Self, Error> {
        let super::named::Dialect::Antigravity { session_id, user_agent } = settings.dialect() else {
            return Err(Error::config("Antigravity requires a Cloud Code login"));
        };
        settings.budget(&request.model)?.apply(&mut request)?;
        let input = protocol_request(&request);
        let session = session_id.as_deref().or(request.session_id.as_deref());
        let mut payload = provider_antigravity::application_envelope(host, &json!(input), project, session)
            .map_err(crate::provider_http::policy::Fault::configuration)?;
        super::extension::cloud(&mut payload, request.provider_options.as_deref())?;
        let mut wire = Encoding {
            think_tags: None,
            id: "antigravity",
            display_name: "Antigravity",
            credential: Credential::Bearer,
            headers: std::iter::once(("accept".into(), "text/event-stream".into()))
                .chain(provider_antigravity::public_headers(user_agent))
                .collect(),
            body: payload.to_string(),
        };
        wire.extend_headers(request.provider_options.as_deref())?;
        Ok(Self::encoded(wire, input, request, destination))
    }
}

impl super::ModelProtocol {
    /// Default response budgets. Image models on Cloud Code accept SSE events up to 12 Mi characters.
    pub fn stream_defaults(self, model: &str) -> crate::http::SseLimits {
        match self {
            Self::Antigravity => provider_antigravity::stream_defaults(model),
            _ => Default::default(),
        }
    }
}
