//! Shared bounds and diagnostics for skill policy documents.
use super::{MAX_DEPTH, MAX_NODES, Value, policy_fault};

/// Checks one document. Start empty and count values, including collections, but not mapping keys.
#[derive(Default)]
pub struct YamlBudget {
    nodes: usize,
}

impl YamlBudget {
    /// Charge one node before constructing it. The top-level value has depth zero.
    pub fn visit(&mut self, path: &str, depth: usize) -> Result<(), Value> {
        self.nodes = self.nodes.saturating_add(1);
        let message = if self.nodes > MAX_NODES {
            format!("skill metadata '{path}' exceeds {MAX_NODES} YAML nodes")
        } else if depth > MAX_DEPTH {
            format!("skill metadata '{path}' exceeds YAML depth {MAX_DEPTH}")
        } else {
            return Ok(());
        };
        Err(policy_fault("RangeError", message))
    }

    /// Include the source path even if the parser does not provide a location.
    pub fn syntax(path: &str, message: &str) -> String {
        format!("skill metadata '{path}' is invalid YAML: {message}")
    }

    /// Anchors may be declared but alias expansion is disabled.
    pub fn aliases(path: &str) -> String {
        format!("skill metadata '{path}' contains unsupported YAML aliases")
    }
}
