//! Resolve provider catalog entries with the same context and output limits as prepared calls.
mod windows;
use crate::{provider_http::policy, run_engine::agent::Error};
use serde::{Deserialize, Serialize};
pub use windows::{ContextPolicies, ModelContextPolicy, PricingWarning};

/// An advertised generation model. All limits are in tokens. Absent fields
/// inherit the route defaults where available.
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogModel {
    /// Wire model identifier.
    pub id: String,
    /// Display name. Defaults to the id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Optional detail for similar variants.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Accepted input types. Missing means the model can read all inputs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_modalities: Option<Vec<crate::run_engine::agent::InputModality>>,
    /// Combined input and output capacity.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u32>,
    /// Normal combined capacity before overrides.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_context_window: Option<u32>,
    /// Hard combined capacity.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_context_window: Option<u32>,
    /// Standard input price threshold. Unknown by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub standard_price_input_tokens: Option<u32>,
    /// Maximum output capacity.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    /// Output budget when the request omits it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_max_tokens: Option<u32>,
    /// Public endpoint headers, after the route and before the caller. Empty by default.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub headers: std::collections::BTreeMap<String, String>,
    /// JSON body overrides at the same precedence. Empty by default.
    #[serde(skip_serializing_if = "serde_json::Map::is_empty")]
    pub body: serde_json::Map<String, serde_json::Value>,
}

impl CatalogModel {
    pub(super) fn configured<'a>(models: &'a [Self], id: &str) -> Option<&'a Self> {
        let Ok(selected) = crate::provider_http::snapshot::configured_model(models, |entry| {
            Ok::<_, std::convert::Infallible>(entry.id == id)
        });
        selected
    }

    /// Advertise a model with no overrides.
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            ..Self::default()
        }
    }
}

pub use crate::composition::registry::catalog::ModelInfo;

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

/// Available thinking budgets in display order.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Reasoning {
    /// Choices advertised by this model.
    pub efforts: Vec<crate::provider_anthropic::Effort>,
}

/// Named model including the computed limits used by generation.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedModel {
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

pub(super) fn resolve(config: &super::ProviderConfig, entry: &CatalogModel) -> Result<ResolvedModel, Error> {
    let model = serde_json::to_value(entry).map_err(|e| Error::config(e.to_string()))?;
    let resolved = policy::catalog::resolve_model(
        config.provider(),
        &model,
        config.default_max_tokens,
        config.default_context_window,
    )
    .map_err(policy::Fault::configuration)?;
    let result: ResolvedModel = serde_json::from_value(resolved).map_err(|e| Error::config(e.to_string()))?;
    #[cfg(feature = "wire-anthropic-messages")]
    if config.dialect.protocol() == super::ModelProtocol::AnthropicMessages {
        return Ok(ResolvedModel {
            reasoning: Some(anthropic_reasoning()?),
            ..result
        });
    }
    Ok(result)
}

#[cfg(feature = "wire-anthropic-messages")]
fn anthropic_reasoning() -> Result<Reasoning, Error> {
    let dialect = crate::wire::anthropic::default_dialect();
    let mut efforts = Vec::new();
    if let Some(budgets) = dialect.get("budgets").and_then(serde_json::Value::as_object) {
        for (id, budget) in budgets {
            let effort = crate::provider_anthropic::effort(id, budget.as_f64(), || {
                Ok(budget
                    .to_string()
                    .as_bytes()
                    .rchunks(3)
                    .rev()
                    .filter_map(|bytes| std::str::from_utf8(bytes).ok())
                    .collect::<Vec<_>>()
                    .join(","))
            })
            .map_err(policy::Fault::configuration)?;
            efforts.push(effort);
        }
    }
    Ok(Reasoning { efforts })
}

impl crate::provider_http::discovery::CatalogPolicy {
    /// Accept a bounded list. Discovery errors and oversized snapshots are treated
    /// as unavailable metadata, without preventing model execution.
    pub fn discovered(&self, result: Result<Vec<CatalogModel>, Error>) -> Option<std::sync::Arc<[CatalogModel]>> {
        use crate::provider_http::policy::configuration::{length_number, validate_bytes, validate_count};
        let rows = result.ok()?;
        validate_count(length_number(rows.len()), f64::from(self.limits.models)).ok()?;
        let bytes = serde_json::to_vec(&rows).ok()?.len();
        validate_bytes(length_number(bytes), f64::from(self.limits.bytes)).ok()?;
        Some(rows.into())
    }
}
