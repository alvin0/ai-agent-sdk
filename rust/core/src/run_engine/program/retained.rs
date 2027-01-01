//! Retain bounded child values for the current turn and captured tool generation.
use crate::run_engine::ToolId;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Schema {
    Validated,
    Unchecked,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Definition {
    pub(super) tool: ToolId,
    pub(super) generation: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Provenance {
    pub(super) tool_name: String,
    pub(super) call_id: String,
    pub(super) parent_call_id: String,
    pub(super) stored_at: u64,
}

#[derive(Serialize)]
pub(super) struct Value {
    pub(super) value: Box<RawValue>,
    pub(super) schema: Schema,
    pub(super) provenance: Provenance,
}

struct Entry {
    owner: ToolId,
    source: Definition,
    expires_at: u64,
    record: Value,
}

#[derive(Clone, Copy)]
pub(super) struct Limits {
    pub(super) ttl_ms: u64,
    pub(super) max_entries: usize,
    pub(super) max_entry_bytes: usize,
    pub(super) max_total_bytes: usize,
}

#[derive(Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Refused {
    Closed,
    EntryTooLarge,
    StoreFull,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Unavailable {
    Closed,
    Unknown,
    Expired,
    Stale,
}

pub(super) struct Input {
    pub(super) owner: ToolId,
    pub(super) source: Definition,
    pub(super) provenance: Provenance,
    pub(super) value: Box<RawValue>,
    pub(super) schema: Schema,
}

pub(super) struct Store {
    limits: Limits,
    seed: String,
    sequence: u64,
    entries: BTreeMap<String, Entry>,
    total_bytes: usize,
    closed: bool,
}

impl Store {
    pub(super) fn source_name(&self, handle: &str) -> Option<&str> {
        Some(&self.entries.get(handle)?.record.provenance.tool_name)
    }
    pub(super) fn new(limits: Limits, seed: String) -> Self {
        Self {
            limits,
            seed,
            sequence: 0,
            entries: BTreeMap::new(),
            total_bytes: 0,
            closed: false,
        }
    }

    pub(super) fn save(&mut self, input: Input) -> Result<String, Refused> {
        if self.closed {
            return Err(Refused::Closed);
        }
        let now = input.provenance.stored_at;
        self.evict(now);
        let bytes = input.value.get().len();
        if bytes > self.limits.max_entry_bytes {
            return Err(Refused::EntryTooLarge);
        }
        let total = self.total_bytes.checked_add(bytes).ok_or(Refused::StoreFull)?;
        if self.entries.len() >= self.limits.max_entries || total > self.limits.max_total_bytes {
            return Err(Refused::StoreFull);
        }
        let handle = format!(
            "ph_{}",
            crate::run_engine::trace::message_id(b"agent-sdk program result\0", self.seed.as_bytes(), self.sequence)
        );
        self.sequence = self.sequence.checked_add(1).ok_or(Refused::StoreFull)?;
        self.entries.insert(
            handle.clone(),
            Entry {
                owner: input.owner,
                source: input.source,
                expires_at: now.saturating_add(self.limits.ttl_ms),
                record: Value {
                    value: input.value,
                    schema: input.schema,
                    provenance: input.provenance,
                },
            },
        );
        self.total_bytes = total;
        Ok(handle)
    }

    pub(super) fn load(
        &mut self,
        handle: &str,
        (owner, current): (ToolId, Option<Definition>),
        now: u64,
    ) -> Result<&Value, Unavailable> {
        if self.closed {
            return Err(Unavailable::Closed);
        }
        let entry = self
            .entries
            .get(handle)
            .filter(|entry| entry.owner == owner)
            .ok_or(Unavailable::Unknown)?;
        if now >= entry.expires_at {
            self.remove(handle);
            return Err(Unavailable::Expired);
        }
        self.entries
            .get(handle)
            // Both hosts resolve the producer by the retained provenance name.
            // A slot is for dispatch only. Another tool can be removed before it.
            .filter(|entry| current.is_some_and(|now| now.generation == entry.source.generation))
            .map(|entry| &entry.record)
            .ok_or(Unavailable::Stale)
    }

    pub(super) fn release(&mut self, handle: &str, owner: ToolId) -> bool {
        if self.entries.get(handle).is_some_and(|entry| entry.owner == owner) {
            self.remove(handle);
            return true;
        }
        false
    }

    pub(super) fn close(&mut self) {
        self.closed = true;
        self.entries.clear();
        self.total_bytes = 0;
    }

    fn evict(&mut self, now: u64) {
        self.entries.retain(|_, entry| {
            if now < entry.expires_at {
                return true;
            }
            self.total_bytes -= entry.record.value.get().len();
            false
        });
    }

    fn remove(&mut self, handle: &str) {
        if let Some(entry) = self.entries.remove(handle) {
            self.total_bytes -= entry.record.value.get().len();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Definition, Input, Limits, Provenance, Refused, Schema, Store, ToolId, Unavailable};
    use serde_json::value::RawValue;

    fn input(owner: ToolId, source: Definition, at: u64) -> Result<Input, serde_json::Error> {
        Ok(Input {
            owner,
            source,
            provenance: Provenance {
                tool_name: "read".into(),
                call_id: "child".into(),
                parent_call_id: "parent".into(),
                stored_at: at,
            },
            value: RawValue::from_string("42".into())?,
            schema: Schema::Validated,
        })
    }

    fn saved() -> Result<(Store, ToolId, Definition, String), String> {
        let owner = ToolId(1);
        let source = Definition {
            tool: ToolId(2),
            generation: 6,
        };
        let mut store = Store::new(
            Limits {
                ttl_ms: 10,
                max_entries: 1,
                max_entry_bytes: 16,
                max_total_bytes: 16,
            },
            String::from("seed"),
        );
        let row = |at| input(owner, source, at).map_err(|error| error.to_string());
        let handle = store.save(row(100)?).map_err(|error| format!("{error:?}"))?;
        Ok((store, owner, source, handle))
    }

    #[test]
    fn a_slot_change_keeps_the_result_but_a_new_producer_revokes_it() -> Result<(), String> {
        let (mut store, owner, source, handle) = saved()?;
        for now in 100..110 {
            let moved = Definition {
                tool: ToolId(0),
                ..source
            };
            assert!(store.load(&handle, (owner, Some(moved)), now).is_ok());
            let other = Definition {
                generation: 7,
                ..source
            };
            assert!(matches!(
                store.load(&handle, (owner, Some(other)), now),
                Err(Unavailable::Stale)
            ));
        }
        Ok(())
    }

    #[test]
    fn loads_only_for_owner_and_generation_and_reclaims_totals_at_expiry() -> Result<(), String> {
        let (mut store, owner, source, handle) = saved()?;
        let row = |at| input(owner, source, at).map_err(|error| error.to_string());
        for now in 100..110 {
            assert!(store.load(&handle, (owner, Some(source)), now).is_ok());
            assert!(matches!(
                store.load(&handle, (ToolId(3), Some(source)), now),
                Err(Unavailable::Unknown)
            ));
            assert!(matches!(
                store.load(&handle, (owner, None), now),
                Err(Unavailable::Stale)
            ));
        }
        assert_eq!(store.save(row(109)?), Err(Refused::StoreFull));
        assert!(matches!(
            store.load(&handle, (owner, Some(source)), 110),
            Err(Unavailable::Expired)
        ));
        let second = store.save(row(110)?).map_err(|error| format!("{error:?}"))?;
        assert_ne!(handle, second);
        assert!(!store.release(&second, ToolId(3)));
        assert!(store.release(&second, owner));
        store.close();
        assert_eq!(store.save(row(110)?), Err(Refused::Closed));
        Ok(())
    }
}
