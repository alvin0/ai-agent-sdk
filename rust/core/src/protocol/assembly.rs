use std::{error::Error, fmt};

/// Closure state for the host's partially assembled blocks.
///
/// Slots identify partials, independent of the host's stream indexes. The host
/// caches the last permission to admit a close or delta without crossing the
/// binding on streamed deltas and refused duplicates.
#[derive(Default)]
pub struct BlockCloseLedger {
    accepts_delta: Vec<bool>,
}

#[derive(Debug, Eq, PartialEq)]
pub struct InvalidAssemblySlot;

impl fmt::Display for InvalidAssemblySlot {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid block assembly slot")
    }
}

impl Error for InvalidAssemblySlot {}

impl BlockCloseLedger {
    /// Record the payload read by an admitted close. Pass -1 for a new slot.
    /// The result is the slot for an open partial or its bitwise complement
    /// for a closed one. A getter can reenter before the outer assignment and
    /// the outer call can then update the inner call's slot.
    pub fn commit(&mut self, slot: i32, has_block: bool) -> Result<i32, InvalidAssemblySlot> {
        let accepts_delta = !has_block;
        let committed_slot = if slot == -1 {
            let allocated = i32::try_from(self.accepts_delta.len()).map_err(|_| InvalidAssemblySlot)?;
            self.accepts_delta.push(accepts_delta);
            allocated
        } else {
            let index = usize::try_from(slot).map_err(|_| InvalidAssemblySlot)?;
            let state = self.accepts_delta.get_mut(index).ok_or(InvalidAssemblySlot)?;
            *state = accepts_delta;
            slot
        };
        Ok(if accepts_delta { committed_slot } else { !committed_slot })
    }
}

#[cfg(test)]
mod tests {
    use super::{BlockCloseLedger, InvalidAssemblySlot};

    #[test]
    fn keeps_the_slot_when_an_outer_close_replaces_the_inner_payload() -> Result<(), InvalidAssemblySlot> {
        let mut ledger = BlockCloseLedger::default();
        let closed = ledger.commit(-1, true)?;
        assert_eq!(closed, !0);
        let reopened = ledger.commit(!closed, false)?;
        assert_eq!(reopened, 0);
        assert_eq!(ledger.commit(reopened, true)?, closed);
        Ok(())
    }

    #[test]
    fn tracks_slots_independently_and_rejects_unknown_slots() -> Result<(), InvalidAssemblySlot> {
        let mut ledger = BlockCloseLedger::default();
        let first = ledger.commit(-1, false)?;
        let second = ledger.commit(-1, false)?;
        assert_ne!(first, second);
        assert_eq!(ledger.commit(-2, false), Err(InvalidAssemblySlot));
        assert_eq!(ledger.commit(99, true), Err(InvalidAssemblySlot));
        assert_eq!(ledger.commit(first, true)?, !first);
        assert_eq!(ledger.commit(second, false)?, second);
        Ok(())
    }
}
