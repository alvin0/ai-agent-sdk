//! Projection for externally supplied prefixes, whose sequence numbers can be sparse.
mod dense;
mod packed;
pub use packed::{ReplayError, project_words};

use serde::{Deserialize, Serialize};
use std::{cell::Cell, cmp::Ordering, collections::BTreeMap};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplayRow {
    pub seq: f64,
    pub message: bool,
    #[serde(default)]
    pub replacement: Option<Replacement>,
}

#[derive(Deserialize, Serialize)]
pub struct Replacement {
    pub from: f64,
    pub to: f64,
    pub targets: Option<Vec<f64>>,
}

#[derive(Clone, Copy)]
struct Sequence(f64);

impl Sequence {
    fn new(value: f64) -> Self {
        Self(if value == 0.0 { 0.0 } else { value })
    }
}

impl PartialEq for Sequence {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Sequence {}

impl PartialOrd for Sequence {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Sequence {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.total_cmp(&other.0)
    }
}

/// Return source positions so the binding can reuse original message instances.
pub fn project(rows: &[ReplayRow]) -> Vec<usize> {
    if rows.iter().all(|row| row.replacement.is_none()) {
        return rows
            .iter()
            .enumerate()
            .filter_map(|(position, row)| row.message.then_some(position))
            .collect();
    }

    if let Some(projected) = dense::project(rows) {
        return projected;
    }

    // Each replacement inherits the earliest selected surface slot. Leaving
    // holes keeps all other slots stable, even when sequence and surface order differ.
    let visible = vec![Cell::new(None); rows.len()];
    {
        let mut projection = Projection::default();
        for (position, (row, cell)) in rows.iter().zip(&visible).enumerate() {
            let slot = (position, cell);
            let slot = row
                .replacement
                .as_ref()
                .map_or(slot, |replacement| projection.replace(replacement, slot));
            if row.message {
                slot.1.set(Some(position));
                projection.sequences.insert((Sequence::new(row.seq), slot.0), slot.1);
            }
        }
    }
    visible.into_iter().filter_map(Cell::into_inner).collect()
}

type SurfaceCell<'a> = &'a Cell<Option<usize>>;
type Slot<'a> = (usize, SurfaceCell<'a>);
type SequenceKey = (Sequence, usize);

#[derive(Default)]
struct Projection<'a> {
    sequences: BTreeMap<SequenceKey, SurfaceCell<'a>>,
    selected: Vec<(SequenceKey, SurfaceCell<'a>)>,
}

impl<'a> Projection<'a> {
    fn replace(&mut self, replacement: &Replacement, mut first: Slot<'a>) -> Slot<'a> {
        if let Some(targets) = &replacement.targets {
            for &seq in targets {
                self.remove_range(seq, seq, &mut first);
            }
        } else if replacement.from <= replacement.to {
            self.remove_range(replacement.from, replacement.to, &mut first);
        }
        first
    }

    fn remove_range(&mut self, from: f64, to: f64, first: &mut Slot<'a>) {
        let range = (Sequence::new(from), 0)..=(Sequence::new(to), usize::MAX);
        self.selected
            .extend(self.sequences.range(range).map(|(key, cell)| (*key, *cell)));
        for (key @ (_, slot), cell) in self.selected.drain(..) {
            self.sequences.remove(&key);
            cell.set(None);
            if slot < first.0 {
                *first = (slot, cell);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Replacement, ReplayRow, project};

    fn reference(rows: &[ReplayRow]) -> Vec<usize> {
        let mut visible: Vec<(usize, f64)> = Vec::new();
        for (position, row) in rows.iter().enumerate() {
            let insertion = row.replacement.as_ref().map_or(visible.len(), |replacement| {
                reference_replace(&mut visible, replacement)
            });
            if row.message {
                visible.insert(insertion, (position, row.seq));
            }
        }
        visible.into_iter().map(|(position, _)| position).collect()
    }

    fn reference_replace(visible: &mut Vec<(usize, f64)>, replacement: &Replacement) -> usize {
        let mut insertion = None;
        let mut retained = 0;
        visible.retain(|&(_, sequence)| {
            let remove = replacement.targets.as_ref().map_or_else(
                || replacement.from <= sequence && sequence <= replacement.to,
                |targets| targets.iter().any(|&target| same_sequence(target, sequence)),
            );
            if remove {
                insertion.get_or_insert(retained);
            } else {
                retained += 1;
            }
            !remove
        });
        insertion.unwrap_or(retained)
    }

    fn same_sequence(left: f64, right: f64) -> bool {
        (left == 0.0 && right == 0.0) || left.to_bits() == right.to_bits()
    }

    #[test]
    fn dense_replay_matches_linear_replay_for_mixed_replacements() {
        for seed in 0..32 {
            let rows = (1..=128)
                .map(|seq| {
                    let from = f64::from((seq * 31 + seed) % 121);
                    let to = from + f64::from(seed % 17) / 2.0;
                    ReplayRow {
                        seq: f64::from(seq),
                        message: seq % 3 != 0,
                        replacement: (seq % 5 == 0).then(|| Replacement {
                            from,
                            to,
                            targets: (seq % 2 == 0).then(|| vec![from, from, to, f64::NAN]),
                        }),
                    }
                })
                .collect::<Vec<_>>();
            assert_eq!(project(&rows), reference(&rows), "seed {seed}");
        }
    }

    #[test]
    fn indexed_replay_matches_linear_replay_on_sparse_and_duplicate_sequences() {
        let values = [
            -7.5,
            -0.0,
            0.0,
            1.0,
            9.0,
            64.5,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ];
        for seed in 0..128 {
            let mut state = seed;
            let mut next = || {
                state = (state * 75 + 13) % 65_521;
                state
            };
            let rows = (0_usize..256)
                .map(|position| {
                    let seq = values.get(next() % values.len()).copied().unwrap_or_default();
                    let from = values.get(next() % values.len()).copied().unwrap_or_default();
                    let to = values.get(next() % values.len()).copied().unwrap_or_default();
                    let targets = position.is_multiple_of(2).then(|| vec![from, from, to]);
                    ReplayRow {
                        seq,
                        message: !next().is_multiple_of(4),
                        replacement: next().is_multiple_of(5).then_some(Replacement { from, to, targets }),
                    }
                })
                .collect::<Vec<_>>();
            assert_eq!(project(&rows), reference(&rows), "seed {seed}");
        }
    }
}
