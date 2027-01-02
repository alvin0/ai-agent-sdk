use crate::composition::RouteMap;
use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};
use crate::leaf::capability_constants::{MODEL_DEFAULT_AMBIGUOUS, MODEL_DEFAULT_MISSING, MODEL_ROUTE_UNAVAILABLE};
use crate::registry_topology::ModelSelection;
use serde_json::{Value, json};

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
    let provider = route
        .as_str()
        .filter(|value| target_provider(value))
        .ok_or_else(invalid)?;
    let descriptor = effect("id", Value::Null)?;
    if descriptor.is_null() && input == true {
        return Ok(json!({"provider": provider}));
    }
    let id = descriptor
        .as_str()
        .filter(|value| target_id(value))
        .ok_or_else(invalid)?;
    Ok(json!({"provider": provider, "id": id}))
}

pub(in crate::composition) fn resolve_target(input: &Value, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    let providers = array(input.get("providers"));
    let target = input.get("target");
    let route = target
        .and_then(|target| target.get("provider"))
        .or_else(|| input.get("defaultProvider"));
    let mut routes = RouteMap::default();
    for (ordinal, provider) in (1..).zip(providers) {
        let aliases = array(provider.get("routes")).iter().filter_map(Value::as_str);
        routes.aliases(ordinal, aliases);
    }
    for provider in providers {
        routes.default_model(provider.pointer("/defaultModel/provider").and_then(Value::as_str));
    }
    let explicit_id = target.and_then(|target| target.get("id")).is_some();
    match routes.select(route.and_then(Value::as_str), explicit_id) {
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
    Ok(route_list(&routes))
}

fn route_list(routes: &[String]) -> String {
    if routes.is_empty() {
        "<none>".into()
    } else {
        routes.join(", ")
    }
}

fn unavailable(route: &str, routes: &str) -> String {
    format!("Agent model route {route} is unavailable; configured routes: {routes}")
}

fn target_provider(route: &str) -> bool {
    crate::composition::string_is_bounded(route, 256)
}

fn target_id(id: &str) -> bool {
    crate::composition::string_is_bounded(id, 1024)
}

impl crate::run_engine::agent::RequestTemplate {
    pub(crate) fn check_target(route: &str, id: &str) -> Result<(), crate::run_engine::agent::Error> {
        if target_provider(route) && target_id(id) {
            Ok(())
        } else {
            Err(crate::run_engine::agent::Error::invalid_target())
        }
    }
}

impl crate::run_engine::agent::Error {
    /// Report a missing explicit route in the order in which the host registered its providers.
    pub fn unavailable_model(route: &str, configured: Vec<&str>) -> Self {
        let quote = |text: &str| Value::from(text).to_string();
        let names: Vec<_> = configured.into_iter().map(quote).collect();
        Self::model(MODEL_ROUTE_UNAVAILABLE, unavailable(&quote(route), &route_list(&names)))
    }
}

impl crate::run_engine::agent::Error {
    pub(crate) const INVALID_TARGET: &str = "Agent model target is invalid";

    fn invalid_target() -> Self {
        Self::model(
            crate::leaf::capability_constants::MODEL_TARGET_INVALID,
            Self::INVALID_TARGET,
        )
    }
}

fn unknown_route(effect: &mut PolicyEffect<'_>, route: Option<&Value>, providers: &[Value]) -> PolicyResult {
    let route = quote(effect, route)?;
    let routes = routes(effect, providers)?;
    fault(MODEL_ROUTE_UNAVAILABLE, unavailable(&route, &routes))
}

fn missing_default(effect: &mut PolicyEffect<'_>, route: Option<&Value>, providers: &[Value]) -> PolicyResult {
    let message = if route.is_some() {
        let route = quote(effect, route)?;
        needs_default(&route)
    } else {
        let routes = routes(effect, providers)?;
        needs_target(&routes)
    };
    fault(MODEL_DEFAULT_MISSING, message)
}

fn ambiguous(effect: &mut PolicyEffect<'_>, providers: &[Value]) -> PolicyResult {
    let routes: Vec<_> = providers
        .iter()
        .filter_map(|provider| provider.pointer("/defaultModel/provider"))
        .map(|route| quote(effect, Some(route)))
        .collect::<Result<_, _>>()?;
    fault(MODEL_DEFAULT_AMBIGUOUS, ambiguous_defaults(&routes))
}

fn needs_target(routes: &str) -> String {
    format!(
        "Agent model requires an explicit target or default; give the agent {{ provider, id }} \
        or set defaultModel on one of the configured routes: {routes}"
    )
}

fn ambiguous_defaults(routes: &[String]) -> String {
    format!(
        "Agent model defaults are ambiguous: {} each configure a defaultModel. \
        Resolve it explicitly: set `defaultProvider` on the runtime options to pick one route, \
        or give the agent a {{ provider, id }} model target",
        routes.join(", ")
    )
}

fn fault(code: &str, message: String) -> PolicyResult {
    Err(json!({"name": "AgentSdkError", "code": code, "message": message}))
}
/// Provider route and wire model id. Required together for an explicit target.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct ModelTarget {
    /// Public provider route.
    pub provider: String,
    /// Model id on the route.
    pub id: String,
}

impl ModelTarget {
    /// Create a target. Registration validates both fields.
    pub fn new(provider: impl Into<String>, id: impl Into<String>) -> Self {
        Self {
            provider: provider.into(),
            id: id.into(),
        }
    }
}

fn needs_default(route: &str) -> String {
    format!(
        "Route {route} has no configured model default; give the agent a full target \
        {{ provider: {route}, id: '<model-id>' }} or set defaultModel on that route"
    )
}

impl RouteMap {
    /// Associate a validated default with one registered route. No default is implied by registration.
    pub fn set_default(&mut self, target: &ModelTarget) -> Result<(), crate::run_engine::agent::Error> {
        use crate::run_engine::agent::{Error, RequestTemplate};
        RequestTemplate::check_target(&target.provider, &target.id)?;
        let route = &target.provider;
        let owner = self
            .slot(route)
            .ok_or_else(|| Error::unavailable_model(route, self.ordered()))?;
        self.assign_default(owner, target);
        Ok(())
    }

    /// Resolve an invocation specifying a route but omitting its id.
    pub fn target(&self, route: &str) -> Result<ModelTarget, crate::run_engine::agent::Error> {
        self.agent_target(Some(route), None, false)
    }

    /// Resolve a full target, a provider-only request or a single configured default.
    /// A live registry can supply an explicit route without configuring any defaults.
    pub fn agent_target(
        &self,
        route: Option<&str>,
        id: Option<&str>,
        registered: bool,
    ) -> Result<ModelTarget, crate::run_engine::agent::Error> {
        use crate::run_engine::agent::Error;
        if route.is_some_and(|name| !target_provider(name)) || id.is_some_and(|model| !target_id(model)) {
            return Err(Error::invalid_target());
        }
        match self.select(route, id.is_some()) {
            ModelSelection::Explicit => Ok(ModelTarget::new(route.unwrap_or_default(), id.unwrap_or_default())),
            ModelSelection::UnknownRoute if registered && id.is_some() => {
                Ok(ModelTarget::new(route.unwrap_or_default(), id.unwrap_or_default()))
            }
            ModelSelection::ProviderDefault { owner } => self
                .default_target(owner)
                .cloned()
                .ok_or_else(|| Error::host("route has lost its configured default")),
            ModelSelection::UnknownRoute => Err(Error::unavailable_model(route.unwrap_or_default(), self.ordered())),
            ModelSelection::MissingDefault => Err(Error::model(MODEL_DEFAULT_MISSING, self.missing(route))),
            ModelSelection::Ambiguous => Err(Error::model(MODEL_DEFAULT_AMBIGUOUS, self.ambiguous())),
        }
    }

    fn missing(&self, route: Option<&str>) -> String {
        if let Some(route) = route {
            return needs_default(&Value::from(route).to_string());
        }
        let names: Vec<_> = self.ordered().into_iter().map(|s| Value::from(s).to_string()).collect();
        needs_target(&route_list(&names))
    }

    fn ambiguous(&self) -> String {
        let names: Vec<_> = self
            .ordered()
            .into_iter()
            .filter(|route| matches!(self.select(Some(route), false), ModelSelection::ProviderDefault { .. }))
            .map(|name| Value::from(name).to_string())
            .collect();
        ambiguous_defaults(&names)
    }
}
