//! Claim provider IDs globally and routes independently for each operation.

use std::collections::{BTreeMap, btree_map::Entry};

use super::text_packet;

pub fn operation(kind: &str) -> u8 {
    match kind {
        "model-provider-plugin" => 1,
        "embedding-provider-plugin" => 2,
        _ => 0,
    }
}

#[derive(Default)]
pub struct ProviderClaims {
    ids: BTreeMap<Vec<u16>, u32>,
    routes: BTreeMap<(bool, Vec<u16>), u32>,
    defaults: Vec<Vec<u16>>,
}

impl ProviderClaims {
    /// The packet contains the ID, the default route (empty if absent), and all route aliases.
    pub fn claim(&mut self, embedding: bool, index: u32, packet: &[u16]) -> Option<[u32; 2]> {
        let mut fields = text_packet::fields(packet);
        let id = fields.next()??;
        let default = fields.next()??;
        let routes = fields.collect::<Option<Vec<_>>>()?;
        match self.ids.entry(id.to_vec()) {
            Entry::Occupied(entry) => return Some([1, *entry.get()]),
            Entry::Vacant(entry) => {
                entry.insert(index);
            }
        }
        for route in routes {
            match self.routes.entry((embedding, route.to_vec())) {
                Entry::Occupied(entry) => return Some([2, *entry.get()]),
                Entry::Vacant(entry) => {
                    entry.insert(index);
                }
            }
        }
        if !default.is_empty() {
            self.defaults.push(default.to_vec());
        }
        Some([0, 0])
    }

    pub fn has_default(&self, provider: &[u16]) -> bool {
        self.defaults.iter().any(|route| route == provider)
    }
}
