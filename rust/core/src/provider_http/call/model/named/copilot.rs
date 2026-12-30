//! Routing a named GitHub Copilot model through one of two admitted wire protocols.
use super::{CatalogModel, Dialect, ModelProtocol, ProviderConfig};
use crate::provider_copilot::selection::{self, Declarations};
pub use selection::RouteSource;
use serde::{Deserialize, Serialize};

use std::collections::BTreeMap;

/// Generation endpoints supported by the Copilot adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CopilotEndpoint {
    /// OpenAI Responses.
    Responses,
    /// OpenAI Chat Completions.
    ChatCompletions,
}

impl CopilotEndpoint {
    pub(super) fn protocol(self) -> ModelProtocol {
        match self {
            Self::Responses => ModelProtocol::Responses,
            Self::ChatCompletions => ModelProtocol::ChatCompletions,
        }
    }

    pub(super) fn path(self) -> &'static str {
        match self {
            Self::Responses => crate::wire::responses::ENDPOINT_PATH,
            Self::ChatCompletions => crate::wire::chat::ENDPOINT_PATH,
        }
    }
}

/// How a particular Copilot model will be sent to the provider.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopilotDecision {
    /// Requested model id.
    pub model: String,
    /// Selected wire endpoint.
    pub endpoint: CopilotEndpoint,
    /// Name of the associated protocol.
    pub protocol_id: String,
    /// Winning rule.
    pub source: RouteSource,
}

/// GitHub Copilot generation with one token cache for both endpoint families.
#[derive(Default)]
pub struct Copilot {
    /// Use an alternate API root. Defaults to the official Copilot API.
    pub base_url: Option<String>,
    /// Permit an internal HTTP gateway. Off by default except on loopback.
    pub allow_insecure_http: bool,
    /// Model list. Empty by default. Undeclared model ids may also be sent.
    pub models: Vec<CatalogModel>,
    /// Application route overrides by exact model id, initially empty.
    pub overrides: BTreeMap<String, CopilotEndpoint>,
    /// Model route declarations from the catalog, initially empty.
    pub declared: BTreeMap<String, CopilotEndpoint>,
    /// Prefixes matched without regard to case. None uses the SDK defaults.
    pub responses_model_prefixes: Option<Vec<String>>,
    /// Optional prompt cache key. Defaults to a single random UUID per provider.
    pub prompt_cache_key: Option<String>,
}

/// Endpoint routing settings captured when an adapter is installed.
pub struct CopilotRouter {
    prefixes: Vec<String>,
    overrides: BTreeMap<String, CopilotEndpoint>,
    declared: Declarations<CopilotEndpoint>,
}

impl Copilot {
    /// Capture endpoint settings and initial catalog declarations.
    pub fn router(&self) -> CopilotRouter {
        let mut declared = Declarations::default();
        for (id, endpoint) in &self.declared {
            declared.learn(id.clone(), Some(*endpoint));
        }
        CopilotRouter {
            prefixes: selection::prefixes(self.responses_model_prefixes.clone()),
            overrides: self.overrides.clone(),
            declared,
        }
    }

    /// Configure one side of the adapter with the same catalog and prompt key.
    pub fn side(&self, endpoint: CopilotEndpoint, key: &str) -> ProviderConfig {
        let mut config = ProviderConfig::new(Dialect::Copilot(endpoint, key.to_owned()));
        config.base_url = self.base_url.clone();
        config.allow_insecure_http = self.allow_insecure_http;
        config.models = self.models.clone();
        config
    }
}

impl CopilotRouter {
    /// Record a catalog declaration. Previously routed model ids are unchanged.
    pub fn learn(&mut self, model: impl Into<String>, endpoint: Option<CopilotEndpoint>) {
        self.declared.learn(model.into(), endpoint)
    }

    /// Prefer application overrides, then catalog entries, prefixes, and finally chat.
    /// Once routed, a model retains its decision for this router's lifetime.
    pub fn decide(&mut self, model: &str) -> CopilotDecision {
        let (endpoint, source) = selection::choose(
            self.overrides.get(model).copied(),
            self.declared.lookup(model),
            || selection::allowed(model, self.prefixes.iter().map(String::as_str)),
            (CopilotEndpoint::Responses, CopilotEndpoint::ChatCompletions),
        );
        let id = match endpoint {
            CopilotEndpoint::Responses => crate::protocol_ids::OPENAI_RESPONSES,
            CopilotEndpoint::ChatCompletions => crate::protocol_ids::OPENAI_CHAT_COMPLETIONS,
        };
        CopilotDecision {
            model: model.to_owned(),
            endpoint,
            protocol_id: id.into(),
            source,
        }
    }
}
