//! Routing and handle eviction over references owned by the host.

use std::collections::{BTreeMap, VecDeque};

#[derive(Default)]
pub struct HandleCache {
    capacity: usize,
    recent: VecDeque<u32>,
}

impl HandleCache {
    pub fn new(capacity: u32) -> Self {
        Self {
            capacity: capacity as usize,
            recent: VecDeque::new(),
        }
    }

    /// Use a handle, returning the evicted handle ID or zero.
    pub fn touch(&mut self, id: u32) -> u32 {
        if let Some(index) = self.recent.iter().position(|&candidate| candidate == id) {
            self.recent.remove(index);
        }
        self.recent.push_back(id);
        if self.recent.len() > self.capacity {
            return self.recent.pop_front().unwrap_or_default();
        }
        0
    }

    pub fn clear(&mut self) {
        self.recent.clear();
    }
}

struct Entry {
    owner: u32,
    slot: u32,
}

#[derive(Default)]
struct Route {
    wide: Vec<Entry>,
    by_model: BTreeMap<u32, Vec<Entry>>,
}

/// Model ID zero denotes a route-wide claim. All other IDs are host-interned.
#[derive(Default)]
pub struct Topology {
    routes: BTreeMap<u32, Route>,
}

impl Topology {
    pub fn new(words: &[u32]) -> Self {
        let (rows, _) = words.as_chunks::<4>();
        let mut topology = Self::default();
        for &[route, model, owner, slot] in rows {
            let claims = topology.routes.entry(route).or_default();
            let entries = if model == 0 {
                &mut claims.wide
            } else {
                claims.by_model.entry(model).or_default()
            };
            entries.push(Entry { owner, slot });
        }
        topology
    }

    pub fn resolve(&self, route: u32, model: u32) -> u32 {
        let Some(route) = self.routes.get(&route) else {
            return 0;
        };
        route
            .by_model
            .get(&model)
            .and_then(|entries| entries.last())
            .or_else(|| route.wide.last())
            .map_or(0, |entry| entry.slot)
    }

    /// Returns the position plus one of the model in a conflicting claim.
    /// An empty model slice represents a route-wide claim.
    pub fn conflict(&self, route: u32, owner: u32, models: &[u32]) -> u32 {
        let Some(route) = self.routes.get(&route) else {
            return 0;
        };
        if models.is_empty() {
            return u32::from(route.wide.iter().any(|entry| entry.owner != owner));
        }
        (1u32..)
            .zip(models)
            .filter_map(|(position, model)| {
                let claim = route.by_model.get(model)?.iter().find(|entry| entry.owner != owner)?;
                Some((claim.slot, position))
            })
            .min()
            .map_or(0, |(_, position)| position)
    }
}
