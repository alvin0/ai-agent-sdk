//! Public model context policy inputs and resolution.
use super::{CatalogModel, ContextWindow, Error};
use crate::provider_http::policy::{Fault, catalog::window::Facts};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Technical and pricing facts for one model. Does not register a model.
#[derive(Clone, Copy)]
pub struct ModelContextPolicy {
    /// Normal context capacity in tokens. Required.
    pub default_context_window: u32,
    /// Hard capacity. No additional ceiling by default.
    pub max_context_window: Option<u32>,
    /// Input threshold after which pricing can change. Unknown by default.
    pub standard_price_input_tokens: Option<u32>,
}

/// Owned model rules. By default no overrides or additional policies apply.
#[derive(Default, Clone)]
pub struct ContextPolicies {
    /// Context metadata keyed by wire model ID. Empty by default.
    pub policies: BTreeMap<String, ModelContextPolicy>,
    /// Explicit per-model settings. The first matching entry wins. Empty by default.
    pub models: Vec<CatalogModel>,
    /// Provider-wide context window in tokens. No override by default.
    pub provider_override: Option<u32>,
}

/// Pricing information for a context window. Absent at or below the regular threshold.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum PricingWarning {
    /// Selected window extends past the standard input price threshold.
    ExtendedContextMayCostMore,
}

fn facts(model: Option<&CatalogModel>) -> Facts<u32> {
    Facts {
        window: model.and_then(|v| v.context_window),
        default: model.and_then(|v| v.default_context_window),
        maximum: model.and_then(|v| v.max_context_window),
        standard: model.and_then(|v| v.standard_price_input_tokens),
    }
}

impl ContextPolicies {
    /// Resolve a model's effective context, returning None if no window was declared or inherited.
    pub fn resolve(&self, info: &CatalogModel) -> Result<Option<ContextWindow>, Error> {
        let policy = self.policies.get(&info.id);
        let declared = Facts {
            window: None,
            default: policy.map(|v| v.default_context_window),
            maximum: policy.and_then(|v| v.max_context_window),
            standard: policy.and_then(|v| v.standard_price_input_tokens),
        };
        let configured = facts(self.models.iter().find(|entry| entry.id == info.id));
        let selected = facts(Some(info))
            .resolve(declared, configured, self.provider_override)
            .map_err(Fault::configuration)?;
        Ok(selected.map(|values| ContextWindow {
            context_window: values.window,
            default_context_window: values.default,
            max_context_window: values.maximum,
            standard_price_input_tokens: values.standard,
            pricing_warning: values.warning.then_some(PricingWarning::ExtendedContextMayCostMore),
        }))
    }
}
