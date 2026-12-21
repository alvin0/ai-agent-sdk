//! Keep exact delivered generations and a monotonic report revision.
use super::{Fault, SettlementId, WorkerId};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Received {
    workers: BTreeMap<WorkerId, Delivered>,
    revision: u64,
}

#[derive(Default)]
struct Delivered {
    ranges: BTreeMap<u32, u32>,
}

impl Delivered {
    fn contains(&self, generation: u32) -> bool {
        self.ranges
            .range(..=generation)
            .next_back()
            .is_some_and(|(_, end)| generation <= *end)
    }

    fn insert(&mut self, generation: u32) {
        let before = self
            .ranges
            .range(..generation)
            .next_back()
            .filter(|(_, end)| end.checked_add(1) == Some(generation))
            .map(|(start, _)| *start);
        let after = generation.checked_add(1).and_then(|next| self.ranges.remove(&next));
        let start = before.unwrap_or(generation);
        let end = after.unwrap_or(generation);
        self.ranges.insert(start, end);
    }
}

impl Received {
    pub(super) const fn revision(&self) -> u64 {
        self.revision
    }

    pub(super) fn contains(&self, receipt: SettlementId) -> bool {
        self.workers
            .get(&address(receipt))
            .is_some_and(|known| known.contains(generation(receipt)))
    }

    pub(super) fn insert(&mut self, receipt: SettlementId) -> Result<(), Fault> {
        if !self.contains(receipt) {
            let revision = self.revision.checked_add(1).ok_or(Fault::IdExhausted)?;
            self.workers
                .entry(address(receipt))
                .or_default()
                .insert(generation(receipt));
            self.revision = revision;
        }
        Ok(())
    }

    pub(super) fn extend(&mut self, receipts: impl IntoIterator<Item = SettlementId>) -> Result<(), Fault> {
        for receipt in receipts {
            self.insert(receipt)?;
        }
        Ok(())
    }

    pub(super) fn detach(&mut self, member: WorkerId) {
        self.workers.remove(&member);
    }
}

fn address(receipt: SettlementId) -> WorkerId {
    let [first, second, third, fourth, ..] = receipt.0.to_le_bytes();
    WorkerId::from_slot(u32::from_le_bytes([first, second, third, fourth]))
}

fn generation(receipt: SettlementId) -> u32 {
    let [_, _, _, _, first, second, third, fourth] = receipt.0.to_le_bytes();
    u32::from_le_bytes([first, second, third, fourth])
}

#[cfg(test)]
mod tests {
    use super::{Fault, Received, SettlementId, WorkerId};

    #[test]
    fn remembers_deliveries_without_resetting_revision_on_detach() -> Result<(), Fault> {
        let mut state = Received::default();
        let first = SettlementId(13);
        let current = SettlementId((1 << 32) | 13);
        state.extend([first, current, current, first])?;
        assert_eq!(state.revision(), 2);
        assert!(state.contains(first));
        assert!(state.contains(current));
        state.detach(WorkerId::from_slot(13));
        assert!(!state.contains(current));
        assert_eq!(state.revision(), 2);
        Ok(())
    }
    #[test]
    fn an_out_of_order_result_does_not_claim_an_earlier_generation() -> Result<(), Fault> {
        let mut state = Received::default();
        let receipt = |generation: u32| SettlementId((u64::from(generation) << 32) | 13);
        for value in [6, 1, 2, 4, 5] {
            state.insert(receipt(value))?;
        }
        assert!(!state.contains(receipt(0)));
        assert!(!state.contains(receipt(3)));
        assert!(state.contains(receipt(6)));
        state.insert(receipt(3))?;
        assert_eq!(state.workers.values().next().map(|owner| owner.ranges.len()), Some(1));
        assert_eq!(state.revision(), 6);
        Ok(())
    }
}
