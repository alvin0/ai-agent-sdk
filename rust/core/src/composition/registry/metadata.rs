//! Exact model capabilities are available to local and network providers alike.
use super::catalog::ModelInfo;
use serde::{Deserialize, Serialize};
use std::pin::Pin;

/// Pricing information for a context window. Absent at or below the regular threshold.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum PricingWarning {
    /// Selected window extends past the standard input price threshold.
    ExtendedContextMayCostMore,
}

/// Combined input and output capacities, when known.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextWindow {
    /// Effective capacity.
    pub context_window: u32,
    /// Normal combined capacity before overrides.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_context_window: Option<u32>,
    /// Hard combined capacity.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_context_window: Option<u32>,
    /// Standard input price threshold. Unknown by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub standard_price_input_tokens: Option<u32>,
    /// Indicates an extended context price, absent at or below the threshold.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pricing_warning: Option<PricingWarning>,
}

/// Provider-defined effort identifier. No enumeration or default effort is imposed.
pub type ReasoningEffortId = String;

/// A reasoning effort that the model advertises. This metadata never restricts explicit requests.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ReasoningEffortInfo {
    /// Stable value accepted by the model.
    pub id: ReasoningEffortId,
    /// Human-readable name.
    pub name: String,
    /// Optional distinction between similar efforts. Absent by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

impl From<crate::provider_anthropic::Effort> for ReasoningEffortInfo {
    fn from(value: crate::provider_anthropic::Effort) -> Self {
        Self {
            id: value.id,
            name: value.name,
            description: Some(value.description),
        }
    }
}

/// Available thinking budgets in display order.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Reasoning {
    /// Choices advertised by this model.
    pub efforts: Vec<ReasoningEffortInfo>,
}

/// Named model including the computed limits used by generation.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedModel {
    /// Accepted inputs. Missing capabilities are advisory and permit all inputs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_modalities: Option<Vec<crate::run_engine::agent::InputModality>>,
    /// Output types advertised by the model. Unknown by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_modalities: Option<Vec<crate::run_engine::agent::InputModality>>,
    /// Names of supported provider tools, absent if unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub native_tools: Option<Vec<String>>,
    /// Reasoning controls when advertised by this dialect.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<Reasoning>,
    /// Catalog metadata, including the effective label.
    #[serde(flatten)]
    pub model: ModelInfo,
    /// Resolved context capacity, if known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<ContextWindow>,
    /// Model's hard output capacity, if known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<u32>,
    /// Default output budget, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_max_tokens: Option<u32>,
}

/// Exact or advertised model metadata. Unspecified capabilities remain unknown.
pub type ResolvedModelInfo = ResolvedModel;

/// A single discovery request. Dropping the future releases the pending operation.
pub type ModelDiscovery<T> = Pin<Box<dyn Future<Output = Result<T, crate::run_engine::agent::Error>> + Send>>;

impl ResolvedModel {
    /// Without an advertised label the wire model id is also the name.
    pub fn new(provider: impl Into<String>, id: impl Into<String>) -> Self {
        let id = id.into();
        Self {
            model: ModelInfo {
                provider: provider.into(),
                name: id.clone(),
                id,
                description: None,
            },
            reasoning: None,
            context: None,
            default_max_tokens: None,
            max_output_tokens: None,
            input_modalities: None,
            output_modalities: None,
            native_tools: None,
        }
    }
}

impl ResolvedModel {
    /// Rebase metadata on a public alias, preserving all advertised capabilities.
    pub fn on_route(mut self, provider: impl Into<String>) -> Self {
        self.model.provider = provider.into();
        self
    }

    /// Present the known catalog in provider order with capabilities from the same lookup as dispatch.
    pub fn catalog(
        provider: &str,
        list: &[ModelInfo],
        resolve: impl Fn(&str) -> Result<Self, crate::run_engine::agent::Error>,
    ) -> Result<Vec<Self>, crate::run_engine::agent::Error> {
        list.iter()
            .map(|entry| resolve(&entry.id).map(|model| model.on_route(provider)))
            .collect()
    }
}
