use crate::io::bridge::{PolicyEffect, PolicyResult};
use serde_json::{Value, json};
use std::collections::HashMap;

/// Marker for version-one tool source callbacks.
pub const TOOL_SOURCE_API_VERSION: u32 = 1;
/// Discriminator of a callable tool source.
pub const TOOL_SOURCE_KIND: &str = "tool-source";
pub(crate) const MAX_SOURCES: usize = 128;
pub(crate) const INVALID: &str = "Tool source snapshot is invalid";
pub(crate) use crate::agent_definition::capabilities::CONFLICT_MESSAGE as CONFLICT;

#[derive(Clone, Copy)]
pub(crate) enum SnapshotFailure {
    Aborted,
    Failed,
}

impl SnapshotFailure {
    pub(crate) fn before(aborted: bool) -> Result<(), Self> {
        if aborted { Err(Self::Aborted) } else { Ok(()) }
    }
    pub(crate) fn callback(aborted: bool) -> Self {
        Self::before(aborted).err().unwrap_or(Self::Failed)
    }
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::Aborted => "TOOL_SOURCE_SNAPSHOT_ABORTED",
            Self::Failed => "TOOL_SOURCE_SNAPSHOT_FAILED",
        }
    }
    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::Aborted => "Tool source snapshot was aborted",
            Self::Failed => "Tool source snapshot failed",
        }
    }
}

#[derive(Default)]
pub(crate) struct CatalogBudget {
    tools: usize,
    bytes: u64,
}

impl CatalogBudget {
    pub(crate) fn admit<E>(
        &mut self,
        count: usize,
        bytes: impl FnOnce() -> Result<u64, E>,
        invalid: impl FnOnce() -> E,
    ) -> Result<(), E> {
        let count = self.tools.saturating_add(count);
        if count > 1024 {
            return Err(invalid());
        }
        let bytes = self.bytes.saturating_add(bytes()?);
        if bytes > 16_777_216 {
            return Err(invalid());
        }
        self.tools = count;
        self.bytes = bytes;
        Ok(())
    }
}

pub(super) fn validate(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    if input == true {
        if host("kind", Value::Null)? != TOOL_SOURCE_KIND {
            return Err(fault("TOOL_SOURCE_KIND_MISMATCH", "Tool source kind is unsupported"));
        }
        if host("apiVersion", Value::Null)?.as_f64() != Some(f64::from(TOOL_SOURCE_API_VERSION)) {
            return Err(fault(
                "TOOL_SOURCE_API_UNSUPPORTED",
                "Tool source API version is unsupported",
            ));
        }
    }
    let id = host("id", Value::Null)?;
    if super::bounded_text(&id, 256).is_none() {
        return Err(fault(
            "TOOL_SOURCE_SNAPSHOT_INVALID",
            "Tool source definition is invalid",
        ));
    }
    match host("snapshot", Value::Null)?.as_str() {
        Some("callable") => Ok(id),
        Some("unreadable") => Err(fault(
            "TOOL_SOURCE_SNAPSHOT_INVALID",
            "Tool source snapshot method could not be captured",
        )),
        _ => Err(fault(
            "TOOL_SOURCE_SNAPSHOT_INVALID",
            "Tool source snapshot method is invalid",
        )),
    }
}

fn fault(code: &str, message: &str) -> Value {
    json!({"code": code, "message": message})
}

pub(super) fn sources(host: &mut PolicyEffect<'_>) -> PolicyResult {
    let items = host("sources", json!(MAX_SOURCES))?;
    let count = items.as_u64().unwrap_or_default();
    let mut identities = Vec::new();
    for index in 0..count {
        identities.push(host("capture", json!(index))?);
    }
    source_names(identities.iter().map(Value::as_str))
        .map_err(|(first, index)| conflict("TOOL_SOURCE_ID_CONFLICT", "tool-source-id", first, index))?;
    Ok(Value::Null)
}

pub(crate) fn source_names<'a>(ids: impl Iterator<Item = Option<&'a str>>) -> Result<(), (usize, usize)> {
    let mut seen = HashMap::new();
    for (index, id) in ids.enumerate() {
        let Some(id) = id else { continue };
        if let Some(first) = seen.insert(id, index) {
            return Err((first, index));
        }
    }
    Ok(())
}

fn conflict(code: &str, namespace: &str, first: usize, index: usize) -> Value {
    json!({"code": code, "message": CONFLICT,
        "conflict": {"namespace": namespace, "key": "[redacted]", "firstIndex": first, "secondIndex": index}})
}

pub(super) fn snapshot(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let sources = input.get("count").and_then(Value::as_u64).unwrap_or_default();
    let occupied = input.get("names").and_then(Value::as_array);
    let mut names: HashMap<_, _> = occupied
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(index, name)| Some((name.as_str()?.to_owned(), index)))
        .collect();
    let occupied_count = occupied.map_or(0, Vec::len);
    let mut count = 0usize;
    let mut budget = CatalogBudget::default();
    for index in 0..sources {
        let row = host("snapshot", json!(index))?;
        let revision = row
            .get("revision")
            .and_then(|value| super::bounded_text(value, 256))
            .ok_or_else(invalid_snapshot)?;
        let catalog = host("catalog", Value::Null)?;
        let tools = catalog.as_array().ok_or_else(invalid_snapshot)?;
        budget.admit(
            tools.len(),
            || host("catalogBytes", Value::Null).map(|value| value.as_u64().unwrap_or(u64::MAX)),
            invalid_snapshot,
        )?;
        for (position, tool) in tools.iter().enumerate() {
            let tool = tool.as_str().ok_or_else(invalid_snapshot)?;
            let next = occupied_count.saturating_add(count).saturating_add(position);
            if let Some(first) = names.insert(tool.to_owned(), next) {
                return Err(conflict("TOOL_NAME_CONFLICT", "tool-name", first, next));
            }
        }
        count += tools.len();
        host("accept", json!(revision))?;
    }
    Ok(Value::Null)
}

fn invalid_snapshot() -> Value {
    fault("TOOL_SOURCE_SNAPSHOT_INVALID", INVALID)
}
