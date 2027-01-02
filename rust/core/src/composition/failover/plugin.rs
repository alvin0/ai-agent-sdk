//! Route selection, identity and lifetime of privately installed failover members.
use crate::{composition::ModelTarget, run_engine::agent::Error};
use std::collections::HashSet;

/// Use the explicit value, then the declared one, then the captured one.
/// Evaluate each getter at most once and only when needed.
pub fn first<T, E>(
    explicit: Option<T>,
    declared: impl FnOnce() -> Result<Option<T>, E>,
    captured: impl FnOnce() -> Result<Option<T>, E>,
) -> Result<Option<T>, E> {
    if explicit.is_some() {
        return Ok(explicit);
    }
    let value = declared()?;
    if value.is_some() {
        return Ok(value);
    }
    captured()
}

/// The public name and route list both default to the plugin id.
pub fn or_id<T, E>(value: Option<T>, fallback: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
    value.map_or_else(fallback, Ok)
}

/// Fail before invoking any member setup callback.
pub fn check_members(empty: bool) -> Result<(), &'static str> {
    if empty {
        Err("failoverProviderPlugin requires at least one member")
    } else {
        Ok(())
    }
}

/// A string default identifies the only public route.
pub fn check_default(single: bool) -> Result<(), &'static str> {
    if single {
        Ok(())
    } else {
        Err("A string defaultModel requires exactly one failover route")
    }
}

/// Check the member ids before opening private registries.
pub fn check_ids(distinct: bool) -> Result<(), &'static str> {
    if distinct {
        Ok(())
    } else {
        Err("failoverProviderPlugin members need distinct ids")
    }
}

/// A missing registration. Inputs are quoted as in the public diagnostic.
pub fn missing(id: &str, route: Option<&str>) -> String {
    let route = route.unwrap_or("\"<none>\"");
    format!("failover member {id} registered no adapter for route {route}")
}

/// Failover registrars finish synchronously.
pub fn asynchronous(id: &str) -> String {
    format!("failover member {id} setup must be synchronous")
}

/// Dispose in reverse registration order and attempt all callbacks even after failures.
pub fn dispose<T, E>(members: Vec<T>, mut close: impl FnMut(T) -> Result<(), E>) -> Vec<E> {
    members.into_iter().rev().filter_map(|item| close(item).err()).collect()
}

/// Fallback for a member's replay and reporting id. Plugin ids are mandatory in the Rust API.
pub fn identity(id: Option<String>, route: Option<&str>, plugin: &str) -> String {
    let Ok(value) = first(
        id,
        || Ok::<_, std::convert::Infallible>(route.map(str::to_owned)),
        || Ok(Some(plugin.to_owned())),
    );
    value.unwrap_or_default()
}

/// Find a private member, prioritising a specified route over the declared or first registered route.
pub fn select<'a>(
    id: &str,
    explicit: Option<&'a str>,
    declared: Option<&'a str>,
    registered: &'a [super::super::registry::ProviderInfo],
) -> Result<&'a str, Error> {
    let Ok(route) = first(
        explicit,
        || Ok::<_, std::convert::Infallible>(declared),
        || Ok(registered.first().map(|p| p.id.as_str())),
    );
    route
        .filter(|route| registered.iter().any(|p| p.id == *route))
        .ok_or_else(|| {
            let name = serde_json::Value::from(id).to_string();
            let route = route.map(|x| serde_json::Value::from(x).to_string());
            Error::config(missing(&name, route.as_deref()))
        })
}

/// A plugin can specify a default on one alias or use shorthand for a single public route.
pub enum DefaultModel {
    /// The provider must have exactly one route.
    Id(String),
    /// A full target on one of the declared public aliases.
    Target(ModelTarget),
}

/// Logical provider description before member setup.
pub struct Definition {
    /// Plugin identity and fallback public route.
    pub id: String,
    /// Optional label for the public model adapter.
    pub display_name: Option<String>,
    /// Expose only these routes. Defaults to the plugin id.
    pub routes: Option<Vec<String>>,
    /// None by default.
    pub default_model: Option<DefaultModel>,
}

/// Validated public facts. The host installs one shared adapter for these routes.
pub struct Publication {
    /// Public route names in declaration order.
    pub routes: Vec<String>,
    /// Adapter label.
    pub display: String,
    /// Unspecified when all calls must supply a model.
    pub target: Option<ModelTarget>,
}

impl Definition {
    /// Validate all identities and defaults before installer side effects.
    pub fn publish(self, ids: &[String]) -> Result<Publication, Error> {
        check_members(ids.is_empty()).map_err(Error::config)?;
        let routes = or_id(self.routes, || Ok::<_, Error>(vec![self.id.clone()]))?;
        let display = or_id(self.display_name, || Ok::<_, Error>(self.id.clone()))?;
        let target = match self.default_model {
            Some(DefaultModel::Id(id)) => {
                check_default(routes.len() == 1).map_err(Error::config)?;
                routes.first().map(|r| ModelTarget::new(r, id))
            }
            Some(DefaultModel::Target(target)) => Some(target),
            None => None,
        };
        check_ids(ids.iter().collect::<HashSet<_>>().len() == ids.len()).map_err(Error::config)?;
        let plugin = super::super::registry::installation::ProviderPlugin::new(self.id, &display);
        plugin.validate(false).map_err(|e| Error::config(e.message))?;
        let mut owners = crate::composition::RouteMap::default();
        for route in &routes {
            owners
                .register(route.clone())
                .map_err(|_| Error::config("invalid failover route"))?;
        }
        if let Some(target) = &target {
            owners.set_default(target)?;
        }
        Ok(Publication {
            routes,
            display,
            target,
        })
    }
}
