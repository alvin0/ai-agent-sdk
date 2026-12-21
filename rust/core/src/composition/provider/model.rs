use super::super::bounded_text;
use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};
use crate::leaf::capability_constants::{MODEL_DEFAULT_AMBIGUOUS, MODEL_DEFAULT_MISSING, MODEL_ROUTE_UNAVAILABLE};
use crate::registry_topology::{ModelConfiguration, ModelSelection};
use serde_json::{Value, json};
use std::collections::HashMap;

pub(in crate::composition) fn capture_target(input: &Value, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    let keys = effect("keys", Value::Null)?;
    if keys
        .as_array()
        .is_none_or(|keys| keys.iter().any(|key| key != "provider" && key != "id"))
    {
        return Err(policy_fault("TypeError", "Model target contains unsupported fields"));
    }
    let route = effect("provider", Value::Null)?;
    let invalid = || policy_fault("TypeError", "Invalid bounded composition text");
    let provider = bounded_text(&route, 256).ok_or_else(invalid)?;
    let descriptor = effect("id", Value::Null)?;
    if descriptor.is_null() && input == true {
        return Ok(json!({"provider": provider}));
    }
    let id = bounded_text(&descriptor, 1024).ok_or_else(invalid)?;
    Ok(json!({"provider": provider, "id": id}))
}

pub(in crate::composition) fn resolve_target(input: &Value, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    let providers = array(input.get("providers"));
    let target = input.get("target");
    let route = target
        .and_then(|target| target.get("provider"))
        .or_else(|| input.get("defaultProvider"));
    let mut owners = Vec::new();
    let mut tokens = HashMap::new();
    for (ordinal, provider) in (1..).zip(providers) {
        for route in array(provider.get("routes")).iter().filter_map(Value::as_str) {
            owners.push(ordinal);
            tokens.insert(route, u32::try_from(owners.len()).unwrap_or_default());
        }
    }
    let token = |value: Option<&Value>| {
        value
            .and_then(Value::as_str)
            .map_or(0, |route| tokens.get(route).copied().unwrap_or(u32::MAX))
    };
    let defaults: Vec<_> = providers
        .iter()
        .map(|row| token(row.pointer("/defaultModel/provider")))
        .collect();
    let configuration = ModelConfiguration {
        owner_by_route: &owners,
        defaults_by_owner: &defaults,
        default_route: token(route),
    };
    let explicit_id = target.and_then(|target| target.get("id")).is_some();
    match configuration.select(0, explicit_id) {
        ModelSelection::Explicit => Ok(target.cloned().unwrap_or_default()),
        ModelSelection::ProviderDefault { owner } => {
            let index = usize::try_from(owner.saturating_sub(1)).ok();
            Ok(index
                .and_then(|index| providers.get(index))
                .and_then(|row| row.get("defaultModel"))
                .cloned()
                .unwrap_or_default())
        }
        ModelSelection::UnknownRoute => unknown_route(effect, route, providers),
        ModelSelection::MissingDefault => missing_default(effect, route, providers),
        ModelSelection::Ambiguous => ambiguous(effect, providers),
    }
}

pub(in crate::composition) fn topology(input: &Value) -> Value {
    let mut rows = Vec::new();
    for provider in array(Some(input)) {
        for route in array(provider.get("routes")) {
            let mut row = json!({
                "id": route, "route": route, "name": provider.get("displayName"),
                "pluginId": provider.get("id"), "family": provider.get("family"),
            });
            if provider.pointer("/defaultModel/provider") == Some(route)
                && let Some(row) = row.as_object_mut()
            {
                row.insert(
                    "defaultModel".into(),
                    provider.get("defaultModel").cloned().unwrap_or_default(),
                );
            }
            rows.push(row);
        }
    }
    json!(rows)
}

fn array(value: Option<&Value>) -> &[Value] {
    value.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn quote(effect: &mut PolicyEffect<'_>, value: Option<&Value>) -> Result<String, Value> {
    Ok(effect("quote", value.cloned().unwrap_or_default())?
        .as_str()
        .unwrap_or_default()
        .to_owned())
}

fn routes(effect: &mut PolicyEffect<'_>, providers: &[Value]) -> Result<String, Value> {
    let routes: Vec<_> = providers
        .iter()
        .flat_map(|provider| array(provider.get("routes")))
        .map(|route| quote(effect, Some(route)))
        .collect::<Result<_, _>>()?;
    Ok(if routes.is_empty() {
        "<none>".into()
    } else {
        routes.join(", ")
    })
}

fn unknown_route(effect: &mut PolicyEffect<'_>, route: Option<&Value>, providers: &[Value]) -> PolicyResult {
    let route = quote(effect, route)?;
    let routes = routes(effect, providers)?;
    fault(
        MODEL_ROUTE_UNAVAILABLE,
        format!("Agent model route {route} is unavailable; configured routes: {routes}"),
    )
}

fn missing_default(effect: &mut PolicyEffect<'_>, route: Option<&Value>, providers: &[Value]) -> PolicyResult {
    let message = if route.is_some() {
        let route = quote(effect, route)?;
        format!(
            "Route {route} has no configured model default; give the agent a full target \
            {{ provider: {route}, id: '<model-id>' }} or set defaultModel on that route"
        )
    } else {
        let routes = routes(effect, providers)?;
        format!(
            "Agent model requires an explicit target or default; give the agent {{ provider, id }} \
            or set defaultModel on one of the configured routes: {routes}"
        )
    };
    fault(MODEL_DEFAULT_MISSING, message)
}

fn ambiguous(effect: &mut PolicyEffect<'_>, providers: &[Value]) -> PolicyResult {
    let routes: Vec<_> = providers
        .iter()
        .filter_map(|provider| provider.pointer("/defaultModel/provider"))
        .map(|route| quote(effect, Some(route)))
        .collect::<Result<_, _>>()?;
    let message = format!(
        "Agent model defaults are ambiguous: {} each configure a defaultModel. \
        Resolve it explicitly: set `defaultProvider` on the runtime options to pick one route, \
        or give the agent a {{ provider, id }} model target",
        routes.join(", ")
    );
    fault(MODEL_DEFAULT_AMBIGUOUS, message)
}

fn fault(code: &str, message: String) -> PolicyResult {
    Err(json!({"name": "AgentSdkError", "code": code, "message": message}))
}
