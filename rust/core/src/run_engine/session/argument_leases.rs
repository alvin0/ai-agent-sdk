//! Run-local tool argument identity. A slot can have several revisions while a
//! policy rewrites arguments. A detached wave may retire an older revision
//! after a newer one has already become current.
use std::collections::{BTreeMap, VecDeque, btree_map::Entry};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Slot(u32);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
struct Handle(u32);

pub struct ArgumentLeases {
    next: Option<Handle>,
    // Each chain is newest-first. A full retirement transfers its buffer
    // directly to the host without allocating a second list of handles.
    revisions: BTreeMap<Slot, VecDeque<u32>>,
}

impl Default for ArgumentLeases {
    fn default() -> Self {
        Self::new()
    }
}

impl ArgumentLeases {
    pub fn new() -> Self {
        Self {
            next: Some(Handle(0)),
            revisions: BTreeMap::new(),
        }
    }

    pub fn acquire(&mut self, slot: u32) -> Result<u32, &'static str> {
        let id = self.next.ok_or("Tool argument capability limit reached")?;
        self.next = id.0.checked_add(1).map(Handle);
        self.revisions.entry(Slot(slot)).or_default().push_front(id.0);
        Ok(id.0)
    }

    pub fn current(&self, slot: u32) -> Option<u32> {
        self.revisions.get(&Slot(slot))?.front().copied()
    }

    /// Return the exact capabilities to release, newest first. Replaying an
    /// old ticket, even one from another slot, never invalidates a new head.
    pub fn retire(&mut self, slot: u32, ticket: Option<u32>) -> Vec<u32> {
        let Entry::Occupied(mut entry) = self.revisions.entry(Slot(slot)) else {
            return Vec::new();
        };
        if let Some(id) = ticket {
            // Ids increase monotonically across slots. A retired or foreign
            // ticket falls into a gap, so it cannot release a later revision.
            let Ok(offset) = entry.get().binary_search_by(|live| id.cmp(live)) else {
                return Vec::new();
            };
            if offset != 0 {
                return entry.get_mut().drain(offset..).collect();
            }
        }
        entry.remove().into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detached_revision_cannot_retire_the_replacement() -> Result<(), &'static str> {
        let mut leases = ArgumentLeases::new();
        let first = leases.acquire(7)?;
        let other = leases.acquire(8)?;
        let rewrite = leases.acquire(7)?;
        let current = leases.acquire(7)?;
        assert!(leases.retire(8, Some(rewrite)).is_empty());
        assert_eq!(leases.retire(7, Some(rewrite)), [rewrite, first]);
        assert_eq!(leases.current(7), Some(current));
        assert!(leases.retire(7, Some(rewrite)).is_empty());
        assert_eq!(leases.retire(7, None), [current]);
        assert_eq!(leases.retire(8, None), [other]);
        assert!(leases.revisions.is_empty());
        Ok(())
    }

    #[test]
    fn interleaved_slots_retire_only_the_requested_suffix() -> Result<(), &'static str> {
        for cut in 0..64 {
            let mut leases = ArgumentLeases::new();
            for _ in 0..64 {
                leases.acquire(7)?;
                leases.acquire(9)?;
            }
            assert!(leases.retire(7, Some(2 * cut + 1)).is_empty());
            assert_eq!(
                leases.retire(7, Some(2 * cut)),
                (0..=cut).rev().map(|i| i * 2).collect::<Vec<_>>()
            );
            assert_eq!(
                leases.retire(7, None),
                (cut + 1..64).rev().map(|i| i * 2).collect::<Vec<_>>()
            );
            assert_eq!(
                leases.retire(9, None),
                (0..64).rev().map(|i| i * 2 + 1).collect::<Vec<_>>()
            );
            assert!(leases.revisions.is_empty());
        }
        Ok(())
    }

    #[test]
    fn exhaustion_does_not_destroy_the_last_live_revision() -> Result<(), &'static str> {
        let mut leases = ArgumentLeases::new();
        leases.next = Some(Handle(u32::MAX));
        assert_eq!(leases.acquire(1)?, u32::MAX);
        assert!(leases.acquire(1).is_err());
        assert_eq!(leases.retire(1, None), [u32::MAX]);
        Ok(())
    }
}
