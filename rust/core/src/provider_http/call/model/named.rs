//! Named HTTP providers. Configure once and reuse the same admitted settings on each request.
mod catalog;
pub use super::cloud::Antigravity;
#[cfg(all(feature = "wire-responses", feature = "wire-openai-chat-completions"))]
mod copilot;
#[cfg(all(feature = "wire-responses", feature = "wire-openai-chat-completions"))]
pub use copilot::*;
mod dialect;
mod layers;
mod options;
use super::ModelProtocol;
use crate::{provider_http::policy, run_engine::agent::Error};
pub use catalog::{
    CatalogModel, ContextPolicies, ContextWindow, ModelContextPolicy, ModelInfo, PricingWarning, Reasoning,
    ResolvedModel,
};
pub use dialect::*;
pub(super) use layers::Layers;
pub use options::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Shared settings for a named provider. A connection requires an explicit
/// credential in the host. No files or environment variables are consulted.
pub struct ProviderConfig {
    settings: options::Settings,
    /// Provider and wire settings.
    pub dialect: Dialect,
    /// Use a custom API root. By default use the provider's official root.
    pub base_url: Option<String>,
    /// Permit cleartext HTTP for an explicitly trusted internal gateway. Off by
    /// default. Loopback test endpoints are always allowed by the Rust host.
    pub allow_insecure_http: bool,
    /// Replace the transport header set. None uses JSON and event-stream defaults.
    pub base_headers: Option<BTreeMap<String, String>>,
    /// Public query parameters in wire order. Empty by default. Omit credentials.
    pub query: Vec<(String, String)>,
    /// JSON request overrides applied before model and agent overrides. Empty by default.
    pub body: serde_json::Map<String, Value>,
    /// Additional public endpoint headers, empty by default.
    pub headers: BTreeMap<String, String>,
    /// Advertised models, empty by default. Other model ids remain usable.
    pub models: Vec<CatalogModel>,
    /// Output budget if neither call nor model sets one. No default override.
    pub default_max_tokens: Option<u32>,
    /// Context capacity when the model omits it. No default override.
    pub default_context_window: Option<u32>,
}

impl ProviderConfig {
    /// Start with the provider's official root, no extra headers and an empty catalog.
    pub fn new(dialect: impl Into<Dialect>) -> Self {
        let dialect = dialect.into();
        let (default_max_tokens, default_context_window) = dialect.budgets();
        Self {
            dialect,
            settings: options::Settings::default(),
            base_url: None,
            allow_insecure_http: false,
            base_headers: None,
            query: Vec::new(),
            body: serde_json::Map::new(),
            headers: BTreeMap::new(),
            models: Vec::new(),
            default_max_tokens,
            default_context_window,
        }
    }

    /// Conventional route identifier. An application can also register its own alias.
    pub fn provider(&self) -> &'static str {
        self.dialect.properties().0
    }

    /// Resolve the protocol path relative to the configured API root.
    pub fn endpoint(&self) -> String {
        let (_, base, path) = self.dialect.properties();
        let root = self.base_url.as_deref().unwrap_or(base);
        let suffix = self.suffix(path);
        if suffix.starts_with('/') {
            policy::append_path(root, suffix)
        } else {
            policy::append_path(root, &format!("/{suffix}"))
        }
    }

    /// Resolve context and output budgets. Unknown ids inherit provider defaults.
    pub fn resolve_model(&self, id: &str) -> Result<ResolvedModel, Error> {
        if let Some(entry) = CatalogModel::configured(&self.models, id) {
            return catalog::resolve(self, entry);
        }
        catalog::resolve(self, &CatalogModel::new(id))
    }

    /// Apply typed wire overrides to a codec's defaults without opening a connection.
    pub fn configure_wire(&self, options: &mut Value) {
        self.dialect.configure(options);
        self.apply_settings(options);
    }

    /// Freeze a provider's public settings and validate the advertised catalog.
    pub fn prepare(self) -> Result<PreparedProvider, Error> {
        let mut options = match &self.dialect {
            #[cfg(all(feature = "wire-responses", feature = "wire-openai-chat-completions"))]
            Dialect::Copilot(CopilotEndpoint::ChatCompletions, _) => crate::wire::chat::default_dialect(),
            dialect => dialect.protocol().defaults(),
        };
        self.configure_wire(&mut options);
        let headers = self.headers(&options)?;
        let models = self
            .models
            .iter()
            .map(|entry| catalog::resolve(&self, entry))
            .collect::<Result<Vec<_>, _>>()?;
        let catalog = models.iter().map(|entry| entry.model.clone()).collect();
        Ok(PreparedProvider {
            options,
            headers,
            models,
            catalog,
            fallback: std::sync::OnceLock::new(),
            config: self,
        })
    }

    fn headers(&self, options: &Value) -> Result<Vec<(String, String)>, Error> {
        let protocol = self.dialect.protocol().headers(options);
        let (org, project) = self.dialect.account();
        let mut account = BTreeMap::new();
        if let Some(value) = org {
            account.insert("openai-organization", value);
        }
        if let Some(value) = project {
            account.insert("openai-project", value);
        }
        let transport = self.base_headers.as_ref().map_or_else(
            || json!({"content-type":"application/json","accept":"text/event-stream"}),
            |headers| json!(headers),
        );
        let attribution = json!({"user-agent":crate::leaf::user_agent()});
        let sources = [
            ("transport", transport),
            ("sdk-attribution", attribution),
            ("wire-protocol", protocol),
            ("endpoint", json!(account)),
            ("endpoint", json!(self.headers)),
        ];
        let headers = policy::headers::public_layers(sources).map_err(policy::Fault::configuration)?;
        Ok(headers.into_iter().collect())
    }
}

/// A provider plan with admitted header layers and precomputed model metadata.
pub struct PreparedProvider {
    config: ProviderConfig,
    catalog: Vec<ModelInfo>,
    models: Vec<ResolvedModel>,
    fallback: std::sync::OnceLock<Result<super::budget::Budget, Error>>,
    pub(super) options: Value,
    pub(super) headers: Vec<(String, String)>,
}

impl PreparedProvider {
    pub(super) fn dialect(&self) -> &Dialect {
        &self.config.dialect
    }

    /// Selected codec and default credential scheme.
    pub fn protocol(&self) -> ModelProtocol {
        self.config.dialect.protocol()
    }

    /// Return the modalities advertised for this entry. Unknown models have no restrictions.
    pub fn input_modalities(&self, id: &str) -> Option<&[crate::run_engine::agent::InputModality]> {
        self.config
            .models
            .iter()
            .find(|model| model.id == id)?
            .input_modalities
            .as_deref()
    }

    /// Public model labels in provider order.
    pub fn catalog(&self) -> &[ModelInfo] {
        &self.catalog
    }

    /// Resolve the exact model and its limits before requesting a credential.
    pub fn resolve_model(&self, id: &str) -> Result<ResolvedModel, Error> {
        if let Some(entry) = self.models.iter().find(|entry| entry.model.id == id) {
            return Ok(entry.clone());
        }
        self.config.resolve_model(id)
    }

    pub(super) fn budget(&self, id: &str) -> Result<super::budget::Budget, Error> {
        if let Some(entry) = self.models.iter().find(|entry| entry.model.id == id) {
            return Ok(entry.into());
        }
        // Unlisted models all inherit the same route limits, independent of the id.
        self.fallback
            .get_or_init(|| catalog::resolve(&self.config, &CatalogModel::new(id)).map(|entry| (&entry).into()))
            .clone()
    }

    pub(super) fn bearer(&self) -> bool {
        self.config.dialect.bearer()
    }
}

impl crate::model::ProtocolRequest {
    /// Set optional resolved model metadata. The default is no catalog entry.
    pub fn with_model(mut self, model: &ResolvedModel) -> Self {
        self.extra.insert("model".into(), json!(model));
        self
    }

    /// Read the resolved model, if supplied. Invalid extension data is reported.
    pub fn model(&self) -> serde_json::Result<Option<ResolvedModel>> {
        self.extra.get("model").cloned().map(serde_json::from_value).transpose()
    }
}
