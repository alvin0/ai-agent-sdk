//! Prepare runner and probe environments using the binding's credential filter.
use super::{node, policy::SandboxMode};
use std::collections::{BTreeMap, BTreeSet};

/// Explicit source variables and forwarding policy. The empty default forwards nothing.
/// Names matching the SDK credential filter are always removed.
#[derive(Default, Clone)]
pub struct ConfinedEnvironment {
    values: BTreeMap<String, String>,
    allow: BTreeSet<String>,
    inherit: bool,
}

impl ConfinedEnvironment {
    /// Snapshot source variables, forwarding only baseline names by default.
    pub fn new<K: Into<String>, V: Into<String>>(source: impl IntoIterator<Item = (K, V)>) -> Self {
        Self {
            values: source.into_iter().map(|(k, v)| (k.into(), v.into())).collect(),
            ..Self::default()
        }
    }

    /// Permit additional non-secret names. Empty by default.
    pub fn allow(mut self, names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.allow.extend(names.into_iter().map(Into::into));
        self
    }

    /// Forward all non-secret names. Disabled by default.
    pub fn inherit(mut self, enabled: bool) -> Self {
        self.inherit = enabled;
        self
    }

    /// Sanitize the source without adding confinement markers.
    pub fn filtered(&self) -> BTreeMap<String, String> {
        self.values
            .iter()
            .filter(|(key, _)| node::keep(key, self.inherit, self.allow.contains(*key)))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    }

    /// The exact environment of a probe or command, replacing any supplied markers.
    pub fn for_runner(&self, runner: &str, mode: SandboxMode) -> BTreeMap<String, String> {
        let mut env = self.filtered();
        env.insert(node::ENV_MARKER.to_owned(), runner.to_owned());
        env.insert(node::MODE_ENV_MARKER.to_owned(), mode.token().to_owned());
        env
    }
}
