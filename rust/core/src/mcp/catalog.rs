//! Admission shared by catalog publication and retained tool handles.
use std::collections::HashSet;

#[derive(Default)]
pub(crate) struct Names(HashSet<String>);

impl Names {
    pub(crate) fn unique(&mut self, name: &str) -> bool {
        self.0.insert(name.to_owned())
    }
}

pub(crate) fn duplicate(server: &str, name: &str) -> String {
    format!("MCP server '{server}' produced duplicate tool name '{name}'")
}

pub(crate) fn within<T: PartialOrd>(actual: T, limit: T) -> bool {
    actual <= limit
}

pub(crate) const MAX_REVISION: u64 = 9_007_199_254_740_991;

pub(super) fn advance(revision: u64) -> u64 {
    revision.saturating_add(1).min(MAX_REVISION)
}

pub(crate) fn concurrency_safe<E>(trust: bool, hint: impl FnOnce() -> Result<bool, E>) -> Result<bool, E> {
    Ok(trust && hint()?)
}

pub(crate) fn generation(matches: bool) -> Result<(), &'static str> {
    if matches {
        Ok(())
    } else {
        Err("The MCP connection changed after tool discovery")
    }
}

#[cfg(feature = "js-glue")]
pub(crate) fn advance_displayed(revision: f64) -> Option<f64> {
    let limit = serde_json::Number::from(MAX_REVISION).as_f64()?;
    (revision < limit).then_some(revision + 1.0)
}

#[cfg(feature = "js-glue")]
pub(crate) fn disconnected(server: &str) -> String {
    format!("MCP server '{server}' is not connected")
}

#[cfg(feature = "js-glue")]
pub(crate) fn records_authentication(kind: &str) -> bool {
    !matches!(kind, "none" | "unknown")
}

#[cfg(feature = "js-glue")]
pub(crate) fn project(prefix: &str, rows: &[(String, String)], timeout: Option<f64>) -> Option<Vec<(String, String)>> {
    if timeout.is_some_and(|value| !value.is_finite() || value <= 0.0) {
        return None;
    }
    let mut names = Names::default();
    rows.iter()
        .map(|(remote, description)| {
            let local = format!("{prefix}{remote}");
            if local.is_empty() || !names.unique(&local) || description.is_empty() {
                return None;
            }
            Some((local, description.clone()))
        })
        .collect()
}

/// Definition published to the SDK for a remote tool with a structured result.
pub(crate) fn output_schema(content: serde_json::Value) -> serde_json::Value {
    serde_json::json!({"type":"object","properties":{"structuredContent":content},"required":["structuredContent"]})
}
