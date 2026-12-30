//! Static public application attribution shared by requests and the bindings.
use super::constants;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Public product facts. Use only values safe to send to every provider.
/// The default identifies this SDK and its package version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppIdentity<'a> {
    /// Public product token, by default `ai-agent-sdk`.
    pub product: &'a str,
    /// Product version. The SDK uses its Cargo package version.
    pub version: &'a str,
    /// Public homepage, by default the SDK repository.
    pub url: &'a str,
}

impl Default for AppIdentity<'_> {
    fn default() -> Self {
        Self {
            product: constants::SDK_PRODUCT,
            version: env!("CARGO_PKG_VERSION"),
            url: constants::SDK_URL,
        }
    }
}

impl AppIdentity<'_> {
    /// Render the User-Agent value, including the public homepage comment.
    pub fn user_agent(&self) -> String {
        format!("{}/{} (+{})", self.product, self.version, self.url)
    }

    /// Build fresh lowercase header fields for a provider's public headers.
    pub fn attribution_headers(&self) -> BTreeMap<String, String> {
        BTreeMap::from([("user-agent".to_owned(), self.user_agent())])
    }
}

pub(super) fn format(action: &str, input: &Value) -> Value {
    let text = |key| input.get(key).and_then(Value::as_str).unwrap_or_default();
    let identity = AppIdentity {
        product: text("product"),
        version: text("version"),
        url: text("url"),
    };
    if action == "attributionHeaders" {
        json!(identity.attribution_headers())
    } else {
        Value::String(identity.user_agent())
    }
}
