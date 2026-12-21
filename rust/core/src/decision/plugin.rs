use crate::provider_openai::decision_defaults::{DECISION_PLUGIN_ID, DECISION_ROUTE};

/// Registry defaults for the built-in native decision providers.
pub fn default_plugin_target(kind: &str) -> (&'static str, &'static str) {
    if kind == "typesafe" {
        ("typesafe", "typesafe")
    } else {
        (DECISION_PLUGIN_ID, DECISION_ROUTE)
    }
}
