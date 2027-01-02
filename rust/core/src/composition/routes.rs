//! Stable provider slots shared by session and embedding handles.
use super::string_is_bounded;
use crate::registry_topology::{ModelConfiguration, ModelSelection};
use std::collections::HashMap;

/// An invalid provider registration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RegistrationError {
    /// No usable route was supplied.
    InvalidRoute,
    /// An earlier registration owns the route for this operation.
    Conflict(String),
}

/// Provider order and default model selection, independent of host handles.
#[derive(Default)]
pub struct RouteMap {
    routes: HashMap<String, u32>,
    owners: Vec<u32>,
    defaults: Vec<u32>,
    targets: HashMap<u32, super::ModelTarget>,
}

impl RouteMap {
    /// Route names in registration order, without a lookup table copy on successful calls.
    pub fn ordered(&self) -> Vec<&str> {
        let mut routes: Vec<_> = self.routes.iter().collect();
        routes.sort_unstable_by_key(|entry| entry.1);
        routes.into_iter().map(|(name, _)| name.as_str()).collect()
    }

    /// Register one provider. Slots match registration order, starting at zero.
    pub fn register(&mut self, route: String) -> Result<(), RegistrationError> {
        if !string_is_bounded(&route, 256) {
            return Err(RegistrationError::InvalidRoute);
        }
        if self.routes.contains_key(&route) {
            return Err(RegistrationError::Conflict(route));
        }
        let owner = u32::try_from(self.defaults.len())
            .ok()
            .and_then(|id| id.checked_add(1))
            .ok_or(RegistrationError::InvalidRoute)?;
        self.add(owner, route);
        self.defaults.push(0);
        Ok(())
    }

    /// Record all aliases of an already validated provider.
    pub(super) fn aliases<'a>(&mut self, owner: u32, routes: impl Iterator<Item = &'a str>) {
        for route in routes {
            self.add(owner, route.to_owned());
        }
    }

    /// Resolve provider defaults after all route claims are known.
    pub(super) fn default_model(&mut self, route: Option<&str>) {
        self.defaults.push(self.token(route));
    }

    fn add(&mut self, owner: u32, route: String) {
        self.owners.push(owner);
        self.routes
            .insert(route, u32::try_from(self.owners.len()).unwrap_or_default());
    }

    fn token(&self, route: Option<&str>) -> u32 {
        route.map_or(0, |route| self.routes.get(route).copied().unwrap_or(u32::MAX))
    }

    /// Resolve an explicitly named model or the selected provider's default.
    pub fn select(&self, route: Option<&str>, explicit_id: bool) -> ModelSelection {
        ModelConfiguration {
            owner_by_route: &self.owners,
            defaults_by_owner: &self.defaults,
            default_route: self.token(route),
        }
        .select(0, explicit_id)
    }

    pub(super) fn assign_default(&mut self, index: usize, target: &super::ModelTarget) {
        let token = self.token(Some(&target.provider));
        if let Some(slot) = self.defaults.get_mut(index) {
            *slot = token;
            self.targets.insert(token, target.clone());
        }
    }

    pub(super) fn default_target(&self, owner: u32) -> Option<&super::ModelTarget> {
        let index = usize::try_from(owner.checked_sub(1)?).ok()?;
        self.targets.get(self.defaults.get(index)?)
    }

    /// Find a registered provider for a named model.
    pub fn slot(&self, route: &str) -> Option<usize> {
        let token = self.routes.get(route)?.checked_sub(1)?;
        let owner = self.owners.get(usize::try_from(token).ok()?)?;
        usize::try_from(owner.checked_sub(1)?).ok()
    }
}
