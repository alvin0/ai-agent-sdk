use std::collections::{BTreeMap, HashMap};

/// Ordered slots for settlement reports and retained results. Payloads and
/// object identities are owned by the host.
#[derive(Default)]
pub struct OrderedSlots {
    sequence: u64,
    by_slot: HashMap<u32, u64>,
    in_order: BTreeMap<u64, u32>,
    next_slot: u32,
    available: Vec<u32>,
}

impl OrderedSlots {
    /// Allocate an opaque key for a host object, reusing erased slots.
    pub fn allocate(&mut self) -> Option<u32> {
        while let Some(slot) = self.available.pop() {
            if !self.by_slot.contains_key(&slot) {
                return Some(slot);
            }
        }
        loop {
            self.next_slot = self.next_slot.checked_add(1)?;
            if !self.by_slot.contains_key(&self.next_slot) {
                return Some(self.next_slot);
            }
        }
    }

    /// Insert the slot once, preserving the position of an existing entry.
    pub fn insert(&mut self, slot: u32) {
        if !self.by_slot.contains_key(&slot) {
            self.enqueue(slot);
        }
    }

    /// Refresh an entry's position and return the entry displaced by the limit.
    pub fn retain(&mut self, slot: u32, limit: usize) -> u32 {
        self.erase(slot);
        self.enqueue(slot);
        if self.in_order.len() > limit
            && let Some((_, oldest)) = self.in_order.pop_first()
        {
            self.by_slot.remove(&oldest);
            self.available.push(oldest);
            return oldest;
        }
        0
    }

    pub fn remove(&mut self, slot: u32) -> bool {
        if !self.erase(slot) {
            return false;
        }
        self.available.push(slot);
        true
    }

    fn erase(&mut self, slot: u32) -> bool {
        if let Some(position) = self.by_slot.remove(&slot) {
            self.in_order.remove(&position);
            return true;
        }
        false
    }

    pub fn drain(&mut self, limit: usize) -> Vec<u32> {
        let mut slots = Vec::new();
        for _ in 0..limit {
            let Some((_, slot)) = self.in_order.pop_first() else {
                break;
            };
            self.by_slot.remove(&slot);
            self.available.push(slot);
            slots.push(slot);
        }
        slots
    }

    #[must_use]
    pub fn slots(&self) -> Vec<u32> {
        self.in_order.values().copied().collect()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    fn enqueue(&mut self, slot: u32) {
        self.sequence += 1;
        self.by_slot.insert(slot, self.sequence);
        self.in_order.insert(self.sequence, slot);
    }
}
