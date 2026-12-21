use super::{Replacement, ReplayRow};

/// Dense, one-based sequences can address their active slots directly.
pub(super) fn project(rows: &[ReplayRow]) -> Option<Vec<usize>> {
    project_after(0, rows)
}

/// Initialize append-only prefix slots directly, without constructing one
/// ReplayRow per message merely to read it back in the same order.
pub(super) fn project_after(prefix: usize, rows: &[ReplayRow]) -> Option<Vec<usize>> {
    let len = prefix.checked_add(rows.len())?;
    let first = u32::try_from(prefix).ok()?.checked_add(1)?;
    if rows.iter().zip(first..).any(|(row, seq)| row.seq != f64::from(seq)) {
        return None;
    }

    let mut projection = Projection {
        prefix,
        active: vec![None; rows.len()],
        visible: Vec::with_capacity(len),
        range_budget: len.saturating_mul(2),
    };
    projection.visible.extend(0..prefix);
    projection.visible.resize(len, VACANT);
    for (position, row) in (prefix..).zip(rows) {
        let slot = match &row.replacement {
            Some(replacement) => projection.replace(position, replacement)?,
            None => position,
        };
        if row.message {
            *projection.active.get_mut(position - prefix)? = Some(slot);
            *projection.visible.get_mut(slot)? = position;
        }
    }
    projection.visible.retain(|&position| position != VACANT);
    Some(projection.visible)
}

// Positions index a live Vec and therefore can never equal usize::MAX.
// The append-only prefix is its own inverse until a replacement displaces it.
const VACANT: usize = usize::MAX;

struct Projection {
    prefix: usize,
    active: Vec<Option<usize>>,
    visible: Vec<usize>,
    range_budget: usize,
}

impl Projection {
    fn replace(&mut self, position: usize, replacement: &Replacement) -> Option<usize> {
        let mut slot = position;
        if let Some(targets) = &replacement.targets {
            for index in targets.iter().copied().filter_map(offset) {
                slot = self.remove(index, slot);
            }
            return Some(slot);
        }
        if replacement.from.is_nan()
            || replacement.to.is_nan()
            || replacement.from > replacement.to
            || replacement.to < 1.0
            || position == 0
        {
            return Some(slot);
        }
        let ceiling = f64::from(u32::try_from(position).ok()?);
        let start = offset(replacement.from.ceil().max(1.0))?;
        let end = offset(replacement.to.floor().min(ceiling))?;
        if start <= end {
            self.range_budget = self.range_budget.checked_sub(end - start + 1)?;
            for index in start..=end {
                slot = self.remove(index, slot);
            }
        }
        Some(slot)
    }

    fn remove(&mut self, index: usize, slot: usize) -> usize {
        let removed = if index < self.prefix {
            Some(index)
        } else {
            self.active.get_mut(index - self.prefix).and_then(Option::take)
        };
        if let Some(removed) = removed
            && let Some(visible) = self.visible.get_mut(removed)
            && *visible == index
        {
            *visible = VACANT;
            return slot.min(removed);
        }
        slot
    }
}

fn offset(seq: f64) -> Option<usize> {
    if !(1.0..=f64::from(u32::MAX)).contains(&seq) || seq.fract() != 0.0 {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "validated integral sequence in the one-based u32 range"
    )]
    let index = seq as u32 - 1;
    usize::try_from(index).ok()
}
