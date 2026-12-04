use std::collections::BTreeSet;
use std::fmt;

const REMOVED: u32 = u32::MAX;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidHistoryProjection;

impl fmt::Display for InvalidHistoryProjection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid history projection metadata")
    }
}

impl std::error::Error for InvalidHistoryProjection {}

/// Rebuilds model-visible history as zero-based entry indexes.
///
/// Logs use consecutive, one-based sequence numbers. Each row begins with one opcode:
/// 0 skips a non-message event, 1 appends a message, 2 replaces an inclusive sequence range
/// (followed by its endpoints), and 3 replaces explicit sequences (followed by a count and IDs).
/// A replacement inherits the earliest visible slot removed with it.
pub fn project_history_indexes(entry_count: u32, commands: &[u32]) -> Result<Vec<u32>, InvalidHistoryProjection> {
    project_history_indexes_words(entry_count, commands.iter().copied())
}

pub fn project_history_indexes_words(
    entry_count: u32,
    mut input: impl ExactSizeIterator<Item = u32>,
) -> Result<Vec<u32>, InvalidHistoryProjection> {
    let count = index(entry_count)?;
    if count > input.len() {
        return Err(InvalidHistoryProjection);
    }
    let mut projection = Projection {
        row_slots: vec![REMOVED; count],
        visible_rows: vec![REMOVED; count],
        range_rows: None,
    };
    for row in 0..entry_count {
        let slot = match input.next() {
            Some(0) => continue,
            Some(1) => row,
            Some(2) => projection.replace_range(row, &mut input)?,
            Some(3) => projection.replace_exact(row, &mut input)?,
            _ => return Err(InvalidHistoryProjection),
        };
        projection.insert(row, slot)?;
    }
    if input.next().is_some() {
        return Err(InvalidHistoryProjection);
    }
    Ok(projection
        .visible_rows
        .into_iter()
        .filter(|&row| row != REMOVED)
        .collect())
}

struct Projection {
    row_slots: Vec<u32>,
    visible_rows: Vec<u32>,
    range_rows: Option<BTreeSet<u32>>,
}

impl Projection {
    fn insert(&mut self, row: u32, slot: u32) -> Result<(), InvalidHistoryProjection> {
        *self.row_slots.get_mut(index(row)?).ok_or(InvalidHistoryProjection)? = slot;
        *self
            .visible_rows
            .get_mut(index(slot)?)
            .ok_or(InvalidHistoryProjection)? = row;
        if let Some(visible) = &mut self.range_rows {
            visible.insert(row);
        }
        Ok(())
    }

    fn remove(&mut self, row: u32) -> Result<u32, InvalidHistoryProjection> {
        let slot = self.row_slots.get_mut(index(row)?).ok_or(InvalidHistoryProjection)?;
        let removed = std::mem::replace(slot, REMOVED);
        if removed != REMOVED {
            *self
                .visible_rows
                .get_mut(index(removed)?)
                .ok_or(InvalidHistoryProjection)? = REMOVED;
            if let Some(visible) = &mut self.range_rows {
                visible.remove(&row);
            }
        }
        Ok(removed)
    }

    fn replace_exact(
        &mut self,
        row: u32,
        input: &mut impl Iterator<Item = u32>,
    ) -> Result<u32, InvalidHistoryProjection> {
        let count = input.next().ok_or(InvalidHistoryProjection)?;
        let mut slot = row;
        for _ in 0..count {
            slot = slot.min(self.remove(earlier_row(row, input)?)?);
        }
        Ok(slot)
    }

    fn replace_range(
        &mut self,
        row: u32,
        input: &mut impl Iterator<Item = u32>,
    ) -> Result<u32, InvalidHistoryProjection> {
        let from = earlier_row(row, input)?;
        let to = earlier_row(row, input)?;
        if from > to {
            return Err(InvalidHistoryProjection);
        }
        if self.range_rows.is_none() {
            self.range_rows = Some(self.collect_range_rows()?);
        }
        let targets: Vec<_> = self
            .range_rows
            .as_ref()
            .ok_or(InvalidHistoryProjection)?
            .range(from..=to)
            .copied()
            .collect();
        let mut slot = row;
        for target in targets {
            slot = slot.min(self.remove(target)?);
        }
        Ok(slot)
    }

    fn collect_range_rows(&self) -> Result<BTreeSet<u32>, InvalidHistoryProjection> {
        self.row_slots
            .iter()
            .enumerate()
            .filter(|&(_, &slot)| slot != REMOVED)
            .map(|(row, _)| u32::try_from(row).map_err(|_| InvalidHistoryProjection))
            .collect()
    }
}

fn earlier_row(row: u32, input: &mut impl Iterator<Item = u32>) -> Result<u32, InvalidHistoryProjection> {
    match input.next() {
        Some(seq) if (1..=row).contains(&seq) => Ok(seq - 1),
        _ => Err(InvalidHistoryProjection),
    }
}

fn index(row: u32) -> Result<usize, InvalidHistoryProjection> {
    usize::try_from(row).map_err(|_| InvalidHistoryProjection)
}

#[cfg(test)]
mod tests {
    use super::{InvalidHistoryProjection, project_history_indexes};

    #[test]
    fn replaces_at_first_visible_slot_after_reordering() {
        let commands = [1, 0, 1, 1, 3, 2, 4, 1, 1, 2, 3, 5, 1];
        assert_eq!(project_history_indexes(8, &commands), Ok(vec![6, 5, 7]));
    }

    #[test]
    fn rejects_truncated_and_invalid_range_commands() {
        assert_eq!(project_history_indexes(2, &[1, 3, 2, 1]), Err(InvalidHistoryProjection));
        assert_eq!(project_history_indexes(2, &[1, 2, 0, 1]), Err(InvalidHistoryProjection));
        assert_eq!(project_history_indexes(2, &[1, 2, 1, 2]), Err(InvalidHistoryProjection));
    }
}
