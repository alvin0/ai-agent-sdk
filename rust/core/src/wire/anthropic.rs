//! Anthropic Messages request and stream codec.

/// Adjacent Anthropic user or assistant messages form one wire message.
#[derive(Debug, Default)]
pub struct AnthropicRequest {
    role: Option<u8>,
    groups: u32,
}

impl AnthropicRequest {
    pub fn accept(&mut self, role: u8) -> bool {
        if self.role == Some(role) {
            return false;
        }
        self.role = Some(role);
        self.groups = self.groups.saturating_add(1);
        true
    }

    pub fn cache_group(&self) -> Option<u32> {
        self.groups.checked_sub(2)
    }
}

/// Preserve JS floor/min semantics for the legacy budget model. Zero means
/// disabled. NaN remains distinguishable for callers with manually supplied
/// configuration, as it is in the existing serializer.
pub fn anthropic_thinking_budget(requested: f64, max_tokens: f64) -> f64 {
    if requested <= 0.0 {
        return 0.0;
    }
    let allowance = (max_tokens * 0.75).floor();
    if allowance.is_nan() || requested.is_nan() {
        return f64::NAN;
    }
    let capped = allowance.min(requested);
    if capped < 1024.0 { 0.0 } else { capped }
}

mod binding;
mod request;
mod translate;

pub use super::codec::stringify;
pub use binding::{BindingTranslator, headers_json, metadata_json, serialize_json};
pub(crate) use request::encoded;
pub use request::{
    DEFAULT_MAX_TOKENS, DEFAULT_THINKING_BUDGETS, ENDPOINT_PATH, VERSION, default_dialect, headers, serialize,
    serialize_body,
};
pub use translate::Translator;
