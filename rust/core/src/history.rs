//! Durable compaction lifecycle and model-visible history admission.

mod assistant_tools;
mod event_validation;

pub use assistant_tools::AssistantToolIdIndex;
pub use event_validation::{InvalidEventMetadata, validate_history_metadata};

use std::collections::{BTreeMap, BTreeSet};

const START: u32 = 1;
const SUMMARY: u32 = 2;
const END: u32 = 3;
const COMPLETED: u32 = 1;
const HAS_ERROR: u32 = 2;
const HAS_METRICS: u32 = 4;

#[derive(Debug, Default, Clone)]
struct Compaction {
    summary: bool,
    ended: bool,
}

/// Admission metadata for a history journal transaction.
///
/// The host stores the actual log, messages and extensible payloads.
#[derive(Debug, Default, Clone)]
pub struct HistoryIndex {
    compactions: BTreeMap<Vec<u16>, Compaction>,
    visible: BTreeSet<u32>,
}

impl HistoryIndex {
    #[must_use]
    pub fn compaction_guard(&self, id: &[u16], action: u32) -> u32 {
        match (self.compactions.get(id), action) {
            (None, START) => 0,
            (None, _) => 1,
            (Some(_), START) => 2,
            (Some(state), SUMMARY) if state.summary => 3,
            (Some(state), SUMMARY) if state.ended => 4,
            (Some(state), END) if state.ended => 5,
            _ => 0,
        }
    }

    pub fn record_compaction(&mut self, id: &[u16], action: u32) {
        if self.compaction_guard(id, action) != 0 {
            return;
        }
        if action == START {
            self.compactions.insert(id.to_vec(), Compaction::default());
        } else if let Some(state) = self.compactions.get_mut(id) {
            if action == SUMMARY {
                state.summary = true;
            } else if action == END {
                state.ended = true;
            }
        }
    }

    #[must_use]
    pub fn compaction_outcome(&self, id: &[u16], flags: u32) -> u32 {
        let has_summary = self.compactions.get(id).is_some_and(|state| state.summary);
        match flags & COMPLETED != 0 {
            true if !has_summary => 1,
            true if flags & HAS_ERROR != 0 => 2,
            false if flags & HAS_METRICS != 0 => 3,
            _ => 0,
        }
    }

    /// Return the first unknown target's zero-based input position, or -1.
    /// Zero is a host sentinel for a sparse JS array hole.
    #[must_use]
    pub fn first_invisible(&self, targets: &[u32], skip_zero: bool) -> f64 {
        for (index, target) in targets.iter().enumerate() {
            if (!skip_zero || *target != 0) && !self.visible.contains(target) {
                return u32::try_from(index).map_or(f64::INFINITY, f64::from);
            }
        }
        -1.0
    }

    #[must_use]
    pub fn has_visible_in_range(&self, from: u32, to: u32) -> bool {
        from <= to && self.visible.range(from..=to).next().is_some()
    }

    pub fn remove_range(&mut self, from: u32, to: u32) {
        if from > to {
            return;
        }
        let targets: Vec<_> = self.visible.range(from..=to).copied().collect();
        self.remove_targets(&targets);
    }

    pub fn remove_targets(&mut self, targets: &[u32]) {
        for target in targets {
            self.visible.remove(target);
        }
    }

    pub fn record_message(&mut self, seq: u32) {
        if seq != 0 {
            self.visible.insert(seq);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{COMPLETED, END, HAS_ERROR, HAS_METRICS, HistoryIndex, START, SUMMARY};

    #[test]
    fn distinct_compactions_keep_exact_utf16_keys_and_precise_state_errors() {
        let mut index = HistoryIndex::default();
        let id = [0xD800];
        assert_eq!(index.compaction_guard(&id, SUMMARY), 1);
        index.record_compaction(&id, START);
        assert_eq!(index.compaction_guard(&[0xFFFD], SUMMARY), 1);
        assert_eq!(index.compaction_guard(&id, START), 2);
        assert_eq!(index.compaction_outcome(&id, COMPLETED | HAS_ERROR), 1);
        assert_eq!(index.compaction_outcome(&id, HAS_METRICS), 3);
        index.record_compaction(&id, SUMMARY);
        assert_eq!(index.compaction_outcome(&id, COMPLETED | HAS_ERROR), 2);
        assert_eq!(index.compaction_outcome(&id, COMPLETED | HAS_METRICS), 0);
        index.record_compaction(&id, END);
        assert_eq!(index.compaction_guard(&id, SUMMARY), 3);
        assert_eq!(index.compaction_guard(&id, END), 5);
    }

    #[test]
    fn snapshot_fork_is_independent_and_keeps_ranges_exact() {
        let mut index = HistoryIndex::default();
        for seq in [2, 4, 7] {
            index.record_message(seq);
        }
        let mut fork = index.clone();
        fork.remove_range(2, 4);
        assert!(index.has_visible_in_range(2, 4));
        assert!(!fork.has_visible_in_range(2, 4));
        assert_eq!(fork.first_invisible(&[7, 0, 2], true), 2.0);
        assert_eq!(fork.first_invisible(&[7, 0, 2], false), 1.0);
        fork.remove_targets(&[7]);
        assert_eq!(fork.first_invisible(&[7], true), 0.0);
        assert_eq!(index.first_invisible(&[7], true), -1.0);
    }
}
