//! Ordered provider routes and model choice from captured configuration.

use std::collections::{BTreeMap, HashMap};

/// A route and its host registration are represented by distinct nonzero tokens.
/// Replacing an occupied route preserves insertion order.
#[derive(Default)]
pub struct RegistryTopology {
    positions: HashMap<u32, u64>,
    registrations: BTreeMap<u64, u32>,
    next: u64,
}

impl RegistryTopology {
    /// Read the currently installed registration for one route.
    pub fn get(&self, route: u32) -> u32 {
        self.positions
            .get(&route)
            .and_then(|position| self.registrations.get(position))
            .copied()
            .unwrap_or_default()
    }

    /// Store a registration and return the previous registration or zero.
    pub fn set(&mut self, route: u32, registration: u32) -> u32 {
        if route == 0 || registration == 0 {
            return 0;
        }
        let position = self.positions.entry(route).or_insert_with(|| {
            let position = self.next;
            self.next += 1;
            position
        });
        self.registrations.insert(*position, registration).unwrap_or_default()
    }

    /// Remove a route if it holds the expected registration. Zero matches any occupant.
    pub fn remove(&mut self, route: u32, expected: u32) -> u32 {
        let registration = self.get(route);
        if registration == 0 || (expected != 0 && registration != expected) {
            return 0;
        }
        if let Some(position) = self.positions.remove(&route) {
            self.registrations.remove(&position);
        }
        registration
    }

    /// Read or project active registrations in route insertion order.
    pub fn ordered(&self) -> impl Iterator<Item = u32> + '_ {
        self.registrations.values().copied()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ModelSelection {
    UnknownRoute,
    MissingDefault,
    Ambiguous,
    Explicit,
    ProviderDefault { owner: u32 },
}

/// Route and owner tokens are one-based. Zero denotes an omitted route or
/// model default. An explicit route outside the owner table is unknown.
pub struct ModelConfiguration<'a> {
    pub owner_by_route: &'a [u32],
    pub defaults_by_owner: &'a [u32],
    pub default_route: u32,
}

impl ModelConfiguration<'_> {
    pub fn select(&self, explicit_route: u32, explicit_id: bool) -> ModelSelection {
        let route = if explicit_route == 0 {
            self.default_route
        } else {
            explicit_route
        };
        if route == 0 {
            return select_only_default(self.defaults_by_owner);
        }
        let Some(owner) = one_based(self.owner_by_route, route).filter(|owner| *owner != 0) else {
            return ModelSelection::UnknownRoute;
        };
        if explicit_id {
            return ModelSelection::Explicit;
        }
        if one_based(self.defaults_by_owner, owner) == Some(route) {
            return ModelSelection::ProviderDefault { owner };
        }
        ModelSelection::MissingDefault
    }
}

fn one_based(values: &[u32], token: u32) -> Option<u32> {
    let offset = usize::try_from(token.checked_sub(1)?).ok()?;
    values.get(offset).copied()
}

fn select_only_default(defaults: &[u32]) -> ModelSelection {
    let mut populated = (1..).zip(defaults).filter(|(_, route)| **route != 0);
    match (populated.next(), populated.next()) {
        (None, _) => ModelSelection::MissingDefault,
        (Some(_), Some(_)) => ModelSelection::Ambiguous,
        (Some((owner, _)), None) => ModelSelection::ProviderDefault { owner },
    }
}

/// Decode the binding's compact snapshot, returning scalar opcodes or provider row.
pub fn select_model_words(words: &[u32], explicit_route: u32, explicit_id: bool) -> Option<u32> {
    let [count, default_route, rest @ ..] = words else {
        return None;
    };
    let (owners, defaults) = rest.split_at_checked(usize::try_from(*count).ok()?)?;
    let configuration = ModelConfiguration {
        owner_by_route: owners,
        defaults_by_owner: defaults,
        default_route: *default_route,
    };
    match configuration.select(explicit_route, explicit_id) {
        ModelSelection::UnknownRoute => Some(0),
        ModelSelection::MissingDefault => Some(1),
        ModelSelection::Ambiguous => Some(2),
        ModelSelection::Explicit => Some(3),
        ModelSelection::ProviderDefault { owner } => owner.checked_add(3),
    }
}

#[cfg(test)]
mod tests {
    use super::{RegistryTopology, select_model_words};

    #[test]
    fn replacement_preserves_order_until_removal_and_protects_registration_identity() {
        let mut routes = RegistryTopology::default();
        assert_eq!(routes.set(1, 7), 0);
        assert_eq!(routes.set(2, 9), 0);
        assert_eq!(routes.set(1, 8), 7);
        assert_eq!(routes.remove(1, 7), 0);
        assert_eq!(routes.ordered().collect::<Vec<_>>(), [8, 9]);
        assert_eq!(routes.remove(1, 8), 8);
        assert_eq!(routes.set(1, 11), 0);
        assert_eq!(routes.ordered().collect::<Vec<_>>(), [9, 11]);
        assert_eq!(routes.remove(2, 0), 9);
        assert_eq!(routes.get(2), 0);
    }

    #[test]
    fn selection_prefers_explicit_then_route_bound_then_sole_default() {
        let words = [3, 0, 1, 1, 2, 2, 3];
        assert_eq!(select_model_words(&words, u32::MAX, true), Some(0));
        assert_eq!(select_model_words(&words, 1, false), Some(1));
        assert_eq!(select_model_words(&words, 0, false), Some(2));
        assert_eq!(select_model_words(&words, 1, true), Some(3));
        assert_eq!(select_model_words(&words, 2, false), Some(4));
        assert_eq!(select_model_words(&[3, 3, 1, 1, 2, 2, 3], 0, false), Some(5));
        assert_eq!(select_model_words(&[3, 0, 1], 0, false), None);
        assert_eq!(select_model_words(&[2, 0, 1, 2, 0, 2], 0, false), Some(5));
        assert_eq!(select_model_words(&[0, 0], 0, false), Some(1));
    }
}
