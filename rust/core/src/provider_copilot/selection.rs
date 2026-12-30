//! Endpoint selection and the lifetime of a model's first routing decision.
use serde::{Deserialize, Serialize};
#[path = "selection/defaults.rs"]
mod defaults;
pub use defaults::BASE_URL;
use std::collections::BTreeMap;

/// Source of an endpoint decision, in order of precedence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RouteSource {
    /// The application assigned an endpoint.
    Override,
    /// An entry in the model catalog declared the endpoint.
    Catalog,
    /// The model id starts with a Responses prefix.
    Allowlist,
    /// No other rule matched.
    Default,
}

pub(crate) fn choose<T>(
    specified: Option<T>,
    declared: Option<T>,
    allow: impl FnOnce() -> bool,
    defaults: (T, T),
) -> (T, RouteSource) {
    if let Some(endpoint) = specified {
        (endpoint, RouteSource::Override)
    } else if let Some(endpoint) = declared {
        (endpoint, RouteSource::Catalog)
    } else if allow() {
        (defaults.0, RouteSource::Allowlist)
    } else {
        (defaults.1, RouteSource::Default)
    }
}

pub(crate) fn prefixes(values: Option<Vec<String>>) -> Vec<String> {
    values
        .unwrap_or_else(|| vec!["codex-".into(), "gpt-5".into()])
        .into_iter()
        .filter(|v| !v.is_empty())
        .map(|v| v.to_lowercase())
        .collect()
}

pub(crate) fn allowed<'a>(model: &str, prefixes: impl IntoIterator<Item = &'a str>) -> bool {
    let lower = model.to_lowercase();
    prefixes.into_iter().any(|prefix| lower.starts_with(prefix))
}

/// Declarations are learned once. A lookup before discovery freezes an absent
/// declaration, keeping the adapter on the same protocol for its entire life.
pub struct Declarations<T>(BTreeMap<String, Option<T>>);

impl<T: Clone> Declarations<T> {
    /// Record an endpoint only for a previously unseen model.
    pub fn learn(&mut self, id: String, endpoint: Option<T>) {
        self.0.entry(id).or_insert(endpoint);
    }

    /// Keep a previous declaration, or pin the choice made without one.
    pub fn lookup(&mut self, id: &str) -> Option<T> {
        self.0.entry(id.to_owned()).or_default().clone()
    }
}

impl<T> Default for Declarations<T> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

/// Per-provider cache identity or per-call request identity.
pub fn request_id(bytes: [u8; 16]) -> String {
    crate::provider_antigravity::uuid_bytes(bytes)
}

/// Authentication and editor headers for one model call, in wire order.
pub fn generation_headers<T>(bearer: T, editor: T, plugin: T, id: T) -> [(&'static str, T); 4] {
    [
        ("authorization", bearer),
        ("editor-version", editor),
        ("editor-plugin-version", plugin),
        ("x-request-id", id),
    ]
}
