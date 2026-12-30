//! Ordered provider routes and model choice from captured configuration.

use std::{
    borrow::Borrow,
    collections::{BTreeMap, HashMap},
    hash::Hash,
};

/// A route and its host registration are represented by distinct nonzero tokens.
/// Replacing an occupied route preserves insertion order.
pub type RegistryTopology = OrderedRoutes<u32>;

pub struct OrderedRoutes<Key> {
    positions: HashMap<Key, u64>,
    registrations: BTreeMap<u64, u32>,
    next: u64,
}

impl<Key> Default for OrderedRoutes<Key> {
    fn default() -> Self {
        Self {
            positions: HashMap::new(),
            registrations: BTreeMap::new(),
            next: 0,
        }
    }
}

impl RegistryTopology {
    /// Read the currently installed registration for one route.
    pub fn get(&self, route: u32) -> u32 {
        self.lookup(&route)
    }

    /// Store a registration and return the previous registration or zero.
    pub fn set(&mut self, route: u32, registration: u32) -> u32 {
        if route == 0 || registration == 0 {
            return 0;
        }
        self.install(route, registration)
    }

    /// Remove a route if it holds the expected registration. Zero matches any occupant.
    pub fn remove(&mut self, route: u32, expected: u32) -> u32 {
        self.release(&route, expected)
    }
}

impl<Key: Eq + Hash> OrderedRoutes<Key> {
    fn lookup<Q: Eq + Hash + ?Sized>(&self, route: &Q) -> u32
    where
        Key: Borrow<Q>,
    {
        self.positions
            .get(route)
            .and_then(|position| self.registrations.get(position))
            .copied()
            .unwrap_or_default()
    }

    fn install(&mut self, route: Key, registration: u32) -> u32 {
        let position = self.positions.entry(route).or_insert_with(|| {
            let position = self.next;
            self.next += 1;
            position
        });
        self.registrations.insert(*position, registration).unwrap_or_default()
    }

    fn release<Q: Eq + Hash + ?Sized>(&mut self, route: &Q, expected: u32) -> u32
    where
        Key: Borrow<Q>,
    {
        let registration = self.lookup(route);
        if registration == 0 || (expected != 0 && registration != expected) {
            return 0;
        }
        if let Some(position) = self.positions.remove(route) {
            self.registrations.remove(&position);
        }
        registration
    }

    /// Read or project active registrations in route insertion order.
    pub fn ordered(&self) -> impl Iterator<Item = u32> + '_ {
        self.registrations.values().copied()
    }
}

/// Allocate distinct route and registration tokens for an opaque host store.
#[derive(Default)]
pub struct RegistrySlots {
    pub topology: RegistryTopology,
    last: u32,
}

impl RegistrySlots {
    /// Return the existing or newly allocated route token and its new registration token.
    pub fn reserve(&mut self, route: Option<u32>) -> Option<(u32, u32)> {
        let slots = if route.is_some() { 1 } else { 2 };
        self.last = self.last.checked_add(slots)?;
        Some((route.unwrap_or(self.last - 1), self.last))
    }
}

/// Map provider names to the stable slots used by the JavaScript adapter capability store.
#[derive(Default)]
pub struct RegistryAdapterSlots {
    topology: OrderedRoutes<String>,
    identities: u64,
    last: u32,
}

impl RegistryAdapterSlots {
    pub const SLOTS_EXHAUSTED: &'static str = "Registry has exhausted its slots";
    pub const IDENTITIES_EXHAUSTED: &'static str = "Registry has exhausted its route identities";

    pub fn identity(&mut self) -> Option<String> {
        if self.identities >= (1 << 53) - 1 {
            return None;
        }
        self.identities += 1;
        Some(format!("\0#{}", self.identities))
    }

    /// Replace a lease in one synchronous mutation. All fallible decoding and
    /// capacity checks precede removal, so bad packets cannot partially commit.
    pub fn exchange(&mut self, packet: &str) -> Option<Vec<u32>> {
        let (owned, incoming, observations): (Vec<String>, Vec<String>, Vec<u8>) = serde_json::from_str(packet).ok()?;
        // Facts reflect the exact point before each reentrant adapter effect,
        // not the topology after all effects have returned.
        for flags in &observations {
            if let Some(error) = crate::composition::registry::rejection(*flags) {
                return Some(vec![error.status()]);
            }
        }
        if incoming.len() != observations.len() {
            return None;
        }
        let (removed, installed) = self.publish(owned, incoming)?;
        let mut ids = Vec::with_capacity(1 + removed.len() + installed.len() * 2);
        ids.push(0);
        ids.extend(removed);
        ids.extend(installed.into_iter().flatten());
        Some(ids)
    }

    pub(crate) fn publish(&mut self, owned: Vec<String>, incoming: Vec<String>) -> Option<(Vec<u32>, Vec<[u32; 2]>)> {
        self.last.checked_add(u32::try_from(incoming.len()).ok()?)?;
        let removed = owned.into_iter().map(|key| self.remove(&key)).collect();
        let installed = incoming
            .into_iter()
            .map(|key| self.set(key))
            .collect::<Option<Vec<_>>>()?;
        Some((removed, installed))
    }

    pub fn get(&self, route: &str) -> u32 {
        self.topology.lookup(route)
    }

    /// Allocate a new registration ID and return the previous ID to release.
    pub fn set(&mut self, route: String) -> Option<[u32; 2]> {
        let id = self.last.checked_add(1)?;
        let previous = self.topology.install(route, id);
        self.last = id;
        Some([id, previous])
    }

    pub fn remove(&mut self, route: &str) -> u32 {
        self.topology.release(route, 0)
    }

    pub fn ordered(&self) -> impl Iterator<Item = u32> + '_ {
        self.topology.ordered()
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
    use super::{RegistryAdapterSlots, RegistryTopology, select_model_words};

    #[test]
    fn bad_route_packets_do_not_release_the_previous_registration() {
        let mut routes = super::RegistryAdapterSlots::default();
        assert_eq!(routes.exchange(r#"[[],["a"],[17]]"#), Some(vec![0, 1, 0]));
        for (facts, code) in [(0, 1), (3, 2), (5, 2), (1, 3)] {
            let packet = format!(r#"[["a"],[],[{facts}]]"#);
            assert_eq!(routes.exchange(&packet), Some(vec![code]));
            assert_eq!(routes.get("a"), 1);
        }
        assert_eq!(routes.exchange(r#"[["a"],["b"],[]]"#), None);
        assert_eq!(routes.get("a"), 1);
    }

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

    #[test]
    fn exhausted_adapter_tokens_never_wrap_or_remove_live_routes() {
        let mut slots = RegistryAdapterSlots {
            identities: (1 << 53) - 2,
            last: u32::MAX - 1,
            ..RegistryAdapterSlots::default()
        };
        assert_eq!(slots.identity().as_deref(), Some("\0#9007199254740991"));
        assert_eq!(slots.identity(), None);
        assert_eq!(slots.set("old".into()), Some([u32::MAX, 0]));
        assert_eq!(slots.exchange(r#"[["old"],["new"],[17]]"#), None);
        assert_eq!(slots.set("new".into()), None);
        assert_eq!(slots.get("old"), u32::MAX);
    }
}
