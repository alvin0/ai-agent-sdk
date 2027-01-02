mod model;
pub use model::ModelTarget;

use crate::embedding::preflight::{ProviderClaims, operation};
use crate::io::bridge::{PolicyEffect, PolicyResult};
use serde_json::{Value, json};

pub(super) use model::{capture_target, resolve_target, topology};

const INVALID: &str = "CAPABILITY_STARTUP_FAILED";

fn read(effect: &mut PolicyEffect<'_>, index: &Value, key: &str) -> PolicyResult {
    effect("providerField", json!([index, key]))
}

fn text(value: &Value, limit: usize) -> Result<&str, Value> {
    super::bounded_text(value, limit).ok_or_else(|| fault(INVALID, None, None))
}

pub(super) fn metadata(index: &Value, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    let raw_id = read(effect, index, "id")?;
    let id = text(&raw_id, 256)?;
    let raw_name = read(effect, index, "displayName")?;
    let display_name = text(&raw_name, 1024)?;
    let raw_family = read(effect, index, "family")?;
    let family = if raw_family.is_null() {
        id
    } else {
        text(&raw_family, 256)?
    };
    let raw_routes = read(effect, index, "routes")?;
    let routes = raw_routes
        .as_array()
        .filter(|rows| !rows.is_empty() && rows.len() <= 128)
        .ok_or_else(|| fault(INVALID, None, None))?;
    for route in routes {
        text(route, 256)?;
    }
    let default = effect("defaultModel", index.clone())?;
    let mut result = json!({"id": id, "displayName": display_name, "family": family, "routes": routes});
    if !default.is_null() {
        if !default.get("provider").is_some_and(|target| routes.contains(target)) {
            return Err(fault(INVALID, None, None));
        }
        if let Some(object) = result.as_object_mut() {
            object.insert("defaultModel".into(), default);
        }
    }
    Ok(result)
}

pub(super) fn preflight(input: &Value, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    let whole = input.get("whole") == Some(&Value::Bool(true));
    effect("checkAbort", Value::Null)?;
    let size = effect("providers", json!(128))?;
    let size = size
        .as_u64()
        .filter(|&size| size <= 128)
        .ok_or_else(|| fault(INVALID, None, None))?;
    let mut state = Scan::default();
    for index in 0..size {
        effect("checkAbort", Value::Null)?;
        if let Some(failure) = state.check(index, whole, effect)? {
            if !whole {
                return Err(from_failure(&failure, None));
            }
            state.failures.push(failure);
        }
    }
    if whole {
        effect("checkAbort", Value::Null)?;
    }
    if let Some(first) = state.failures.first() {
        return Err(from_failure(first, Some(&state.failures)));
    }
    let selected = input.get("defaultProvider");
    if let Some(selected) = selected {
        let selected = text(selected, 256)?;
        if !state.claims.has_default(&crate::js_json_utf16::units(selected)) {
            return Err(fault(INVALID, None, None));
        }
    }
    effect("checkAbort", Value::Null)?;
    Ok(json!({"generation": state.generation, "embedding": state.embedding}))
}

#[derive(Default)]
struct Scan {
    claims: ProviderClaims,
    generation: Vec<u32>,
    embedding: Vec<u32>,
    failures: Vec<Value>,
}

impl Scan {
    fn check(&mut self, index: u64, whole: bool, effect: &mut PolicyEffect<'_>) -> Result<Option<Value>, Value> {
        let index = u32::try_from(index).map_err(|_| fault(INVALID, None, None))?;
        let slot = json!(index);
        let kind = effect("kind", slot.clone())?;
        let operation = operation(kind.as_str().unwrap_or_default());
        let code = if operation == 0 || (!whole && operation != 1) {
            Some("CAPABILITY_KIND_MISMATCH")
        } else if effect("apiVersion", slot.clone())?.as_f64() != Some(1.0) {
            Some("CAPABILITY_API_UNSUPPORTED")
        } else {
            None
        };
        if let Some(code) = code {
            return Self::invalid(effect, index, code, whole);
        }
        let provider = effect("metadata", slot)?;
        if provider.is_null() {
            return Self::invalid(effect, index, INVALID, whole);
        }
        self.register(index, operation == 2, &provider)
    }

    fn register(&mut self, index: u32, embedding: bool, provider: &Value) -> Result<Option<Value>, Value> {
        let (result, first) = self.claim(index, embedding, provider)?;
        Ok(match result {
            0 => {
                let indexes = if embedding {
                    &mut self.embedding
                } else {
                    &mut self.generation
                };
                indexes.push(index);
                None
            }
            1 => Some(failure(
                index,
                "CAPABILITY_ID_CONFLICT",
                provider.get("id"),
                Some(first),
            )),
            _ => {
                let code = if embedding {
                    "PROVIDER_OPERATION_CONFLICT"
                } else {
                    "PROVIDER_ROUTE_CONFLICT"
                };
                Some(failure(index, code, provider.get("id"), Some(first)))
            }
        })
    }

    fn claim(&mut self, index: u32, embedding: bool, provider: &Value) -> Result<(u32, u32), Value> {
        let id = provider
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| fault(INVALID, None, None))?;
        let default = provider
            .pointer("/defaultModel/provider")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let routes = provider.get("routes").and_then(Value::as_array).into_iter().flatten();
        let packet: Vec<u16> = [id, default]
            .into_iter()
            .chain(routes.filter_map(Value::as_str))
            .flat_map(|value| {
                let units = crate::js_json_utf16::units(value);
                [0, u16::try_from(units.len()).unwrap_or_default()]
                    .into_iter()
                    .chain(units)
            })
            .collect();
        self.claims
            .claim(embedding, index, &packet)
            .map(|[result, first]| (result, first))
            .ok_or_else(|| fault(INVALID, None, None))
    }

    fn invalid(effect: &mut PolicyEffect<'_>, index: u32, code: &str, whole: bool) -> Result<Option<Value>, Value> {
        let id = if whole {
            effect("id", json!(index))?
        } else {
            Value::Null
        };
        let id = super::bounded_text(&id, 256).map(|_| &id);
        Ok(Some(failure(index, code, id, None)))
    }
}

fn failure(index: u32, code: &str, id: Option<&Value>, first: Option<u32>) -> Value {
    let mut result = serde_json::Map::new();
    result.insert("index".into(), json!(index));
    result.insert("code".into(), json!(code));
    if let Some(id) = id {
        result.insert("pluginId".into(), id.clone());
    }
    if let Some(first) = first {
        result.insert("conflictsWithIndex".into(), json!(first));
    }
    Value::Object(result)
}

fn from_failure(first: &Value, aggregate: Option<&[Value]>) -> Value {
    let code = first.get("code").and_then(Value::as_str).unwrap_or(INVALID);
    let conflict = first.get("conflictsWithIndex").map(|prior| {
        json!({
            "namespace": if code == "CAPABILITY_ID_CONFLICT" { "provider-plugin-id" } else { "provider-route" },
            "key": "[redacted]", "firstIndex": prior, "secondIndex": first.get("index"),
        })
    });
    fault(code, conflict, aggregate)
}

fn fault(code: &str, conflict: Option<Value>, aggregate: Option<&[Value]>) -> Value {
    let mut fields = serde_json::Map::new();
    fields.insert("failureCode".into(), json!(code));
    fields.insert("stage".into(), json!("preflight"));
    fields.insert("reason".into(), json!("invalid"));
    if let Some(conflict) = conflict {
        fields.insert("conflict".into(), conflict);
    }
    if let Some(aggregate) = aggregate {
        fields.insert("aggregate".into(), json!(aggregate));
    }
    Value::Object(fields)
}

/// A plugin's declaration owns these claims before setup can run.
pub(super) fn definition_routes(input: &Value) -> PolicyResult {
    let routes = input.as_array().map_or(&[][..], Vec::as_slice);
    let mut seen = std::collections::HashSet::new();
    if routes.is_empty() || routes.iter().any(|route| !seen.insert(route.as_str())) {
        return Err(crate::io::bridge::policy_fault(
            "TypeError",
            "Provider route claims must be non-empty and unique",
        ));
    }
    Ok(Value::Null)
}

/// A default must belong to a route of this plugin.
pub(super) fn definition_target(input: &Value) -> PolicyResult {
    let target = input.get("provider");
    if input
        .get("routes")
        .and_then(Value::as_array)
        .is_some_and(|rows| rows.iter().any(|row| Some(row) == target))
    {
        return Ok(Value::Null);
    }
    Err(crate::io::bridge::policy_fault(
        "TypeError",
        "Provider default model route is not claimed",
    ))
}

/// The indices are into the already validated, frozen declarations. The host
/// binds their original strings and callbacks without copying those into Rust.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Installation {
    order: Vec<u32>,
    catalog: Vec<Vec<u32>>,
    topology: Value,
    policy: std::collections::BTreeMap<&'static str, u32>,
    schedule: crate::runtime::plugin::Schedule,
    invalid_name_length: u32,
    ready: Value,
}

/// A conflicting claim falls back to the complete diagnostic identity sweep.
pub(super) fn installed(input: &Value) -> Option<Installation> {
    let rows = input.as_array()?;
    let mut scan = Scan::default();
    let mut catalog = Vec::with_capacity(rows.len());
    for (index, provider) in rows.iter().enumerate() {
        let index = u32::try_from(index).ok()?;
        if scan.register(index, false, provider).ok()?.is_some() {
            return None;
        }
        let routes = provider.get("routes")?.as_array()?;
        let count = u32::try_from(routes.len()).ok()?;
        catalog.push((0..count).collect());
    }
    Some(Installation {
        order: scan.generation,
        topology: model::topology(input),
        policy: super::facade_constants::MODEL_CATALOG_DEFAULTS
            .into_iter()
            .map(|(name, value, _)| (name, value))
            .collect(),
        catalog,
        schedule: crate::runtime::plugin::schedule(),
        invalid_name_length: crate::runtime::registry::INVALID_NAME_LENGTH,
        ready: super::activation::covered(true),
    })
}

#[cfg(test)]
mod tests {
    use super::{installed, json};

    #[test]
    fn frozen_definitions_preserve_catalog_order_and_defaults() -> Result<(), &'static str> {
        let definitions = json!([
            {"id":"a","family":"a","displayName":"A","routes":["x","z"],"defaultModel":{"provider":"z","id":"m"}},
            {"id":"b","family":"b","displayName":"B","routes":["y"]}
        ]);
        let plan = installed(&definitions).ok_or("expected installation plan")?;
        assert_eq!(plan.order, [0, 1]);
        assert_eq!(plan.catalog, [vec![0, 1], vec![0]]);
        assert_eq!(plan.topology.pointer("/1/defaultModel/id"), Some(&json!("m")));
        assert_eq!(plan.topology.pointer("/2/route"), Some(&json!("y")));
        let duplicate = json!([{"id":"a","routes":["x"]},{"id":"b","routes":["x"]}]);
        assert!(installed(&duplicate).is_none());
        Ok(())
    }
}
