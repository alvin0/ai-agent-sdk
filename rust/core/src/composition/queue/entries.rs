use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Kind {
    Event,
    RunRecord,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Priority {
    Verbose,
    Normal,
    Critical,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Entry {
    pub(super) ordinal: u64,
    pub(super) kind: Kind,
    pub(super) id: Arc<str>,
    run_id: Arc<str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sequence: Option<f64>,
    pub(super) priority: Priority,
    pub(super) bytes: f64,
}

impl Entry {
    /// Store a validated diagnostic event directly without reconstructing a wire admission.
    pub(super) fn local(event: &serde_json::Value, ordinal: u64, bytes: u32) -> Option<Self> {
        Some(Self {
            ordinal,
            kind: Kind::Event,
            id: event.get("eventId")?.as_str()?.into(),
            run_id: event.pointer("/correlation/runId")?.as_str()?.into(),
            sequence: event.get("sequence")?.as_f64(),
            priority: serde_json::from_value(event.get("priority")?.clone()).ok()?,
            bytes: f64::from(bytes),
        })
    }
}

struct Active {
    entry: Entry,
    insertion: u64,
    eviction: Option<u64>,
    protected: bool,
}

pub(super) struct Entries {
    active: HashMap<u64, Active>,
    fifo: BTreeMap<u64, u64>,
    by_identity: HashMap<Kind, HashMap<Arc<str>, u64>>,
    remembered: HashMap<Kind, BTreeMap<u64, Entry>>,
    evictable: HashMap<Priority, BTreeMap<u64, u64>>,
    order: u64,
    window: f64,
}

impl Entries {
    pub(super) fn new(window: f64) -> Self {
        Self {
            active: HashMap::new(),
            fifo: BTreeMap::new(),
            by_identity: HashMap::new(),
            remembered: HashMap::new(),
            evictable: HashMap::new(),
            order: 0,
            window,
        }
    }

    pub(super) fn identity(&self, kind: Kind, id: &str) -> Option<&Entry> {
        let ordinal = self.by_identity.get(&kind)?.get(id)?;
        self.active
            .get(ordinal)
            .map(|value| &value.entry)
            .or_else(|| self.remembered.get(&kind)?.get(ordinal))
    }

    pub(super) fn insert(&mut self, mut entry: Entry, retain: bool) {
        let ordinal = entry.ordinal;
        let ids = self.by_identity.entry(entry.kind).or_default();
        let previous = ids.insert(entry.id.clone(), ordinal);
        if !retain {
            let remembered = self.remembered.entry(entry.kind).or_default();
            if let Some(previous) = previous {
                remembered.remove(&previous);
            }
            // Adjacent observations often describe the same run, even under concurrency.
            if let Some(last) = remembered
                .values()
                .rev()
                .take(16)
                .find(|last| last.run_id == entry.run_id)
            {
                entry.run_id = Arc::clone(&last.run_id);
            }
            remembered.insert(ordinal, entry);
            if remembered.len() as f64 > self.window
                && let Some((_, oldest)) = remembered.pop_first()
            {
                ids.remove(&oldest.id);
            }
            return;
        }
        self.order += 1;
        let eviction = (entry.priority != Priority::Critical).then_some(self.order);
        if let Some(key) = eviction {
            self.evictable.entry(entry.priority).or_default().insert(key, ordinal);
        }
        self.fifo.insert(self.order, ordinal);
        self.active.insert(
            ordinal,
            Active {
                entry,
                insertion: self.order,
                eviction,
                protected: false,
            },
        );
    }

    pub(super) fn entry(&self, id: u64) -> Option<&Entry> {
        self.active.get(&id).map(|row| &row.entry)
    }

    pub(super) fn contains(&self, id: u64) -> bool {
        self.active.contains_key(&id)
    }

    pub(super) fn len(&self) -> usize {
        self.active.len()
    }

    pub(super) fn remove(&mut self, id: u64) -> Option<(Entry, bool)> {
        let active = self.active.remove(&id)?;
        self.fifo.remove(&active.insertion);
        if let Some(ids) = self.by_identity.get_mut(&active.entry.kind) {
            ids.remove(&active.entry.id);
        }
        if let Some(key) = active.eviction
            && let Some(priority) = self.evictable.get_mut(&active.entry.priority)
        {
            priority.remove(&key);
        }
        Some((active.entry, active.protected))
    }

    pub(super) fn protect(&mut self, id: u64) -> Option<&Entry> {
        let active = self.active.get_mut(&id)?;
        if active.protected {
            return None;
        }
        active.protected = true;
        if let Some(key) = active.eviction.take()
            && let Some(priority) = self.evictable.get_mut(&active.entry.priority)
        {
            priority.remove(&key);
        }
        Some(&active.entry)
    }

    pub(super) fn unprotect(&mut self, id: u64) -> Option<&Entry> {
        let active = self.active.get_mut(&id)?;
        if !active.protected {
            return None;
        }
        active.protected = false;
        if active.entry.priority != Priority::Critical {
            self.order += 1;
            active.eviction = Some(self.order);
            self.evictable
                .entry(active.entry.priority)
                .or_default()
                .insert(self.order, id);
        }
        Some(&active.entry)
    }

    pub(super) fn sort(&mut self, priority: Priority) {
        let Some(queue) = self.evictable.get_mut(&priority) else {
            return;
        };
        let mut ids: Vec<_> = queue.values().copied().collect();
        ids.sort_unstable();
        queue.clear();
        for id in ids {
            self.order += 1;
            if let Some(entry) = self.active.get_mut(&id) {
                entry.eviction = Some(self.order);
            }
            queue.insert(self.order, id);
        }
    }

    pub(super) fn eviction_candidate(&self, priority: Priority) -> Option<u64> {
        self.evictable.get(&priority)?.first_key_value().map(|(_, id)| *id)
    }

    pub(super) fn selected(&self, limit: Option<f64>, unprotected: bool) -> Vec<u64> {
        let limit = limit.unwrap_or(f64::INFINITY);
        let mut selected = Vec::new();
        for active in self.fifo.values().filter_map(|id| self.active.get(id)) {
            if selected.len() as f64 >= limit {
                break;
            }
            if !unprotected || !active.protected {
                selected.push(active.entry.ordinal);
            }
        }
        selected
    }

    pub(super) fn run(&self, run: &str, through: Option<f64>) -> Vec<u64> {
        self.fifo
            .values()
            .filter_map(|id| self.active.get(id))
            .map(|active| &active.entry)
            .filter(|entry| {
                entry.run_id.as_ref() == run
                    && entry.priority == Priority::Critical
                    && entry
                        .sequence
                        .zip(through)
                        .is_none_or(|(sequence, through)| sequence <= through)
            })
            .map(|entry| entry.ordinal)
            .collect()
    }
}
