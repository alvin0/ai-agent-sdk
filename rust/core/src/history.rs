//! Durable compaction lifecycle and model-visible history admission.

pub(crate) mod admission;
mod assistant_tools;
pub mod content;
mod event_validation;
pub mod image_constants;
pub mod image_projection;
pub mod index_codes;
pub mod journal;
pub mod pairing;
pub(crate) mod prefix;
pub(crate) mod replacement;
pub mod replay;
pub mod selectors;
pub mod storage;
pub mod transactions;

pub use assistant_tools::AssistantToolIdIndex;
pub use event_validation::{
    InvalidEventMetadata, validate_history_end_fields, validate_history_metadata, validate_history_prune_fields,
    validate_history_tool_fields,
};

use index_codes::{
    AFTER_END, COMPLETED, DUPLICATE_END, DUPLICATE_START, DUPLICATE_SUMMARY, END, FAILED_WITH_METRICS, HAS_ERROR,
    HAS_METRICS, MISSING, NO_SUMMARY, START, SUMMARY, UNEXPECTED_ERROR,
};
use std::collections::{BTreeMap, BTreeSet};

const RECORD_START: u32 = 4;
const RECORD_SUMMARY: u32 = 5;
const FINISH: u32 = 6;

const USER_INPUT: u8 = 1;
const AGENT_MESSAGE: u8 = 2;
const A2A_MESSAGE: u8 = 3;
const ASSISTANT: u8 = 4;

#[repr(u32)]
enum TerminalInputState {
    Unknown = 0,
    Answered = 1,
    Unanswered = 2,
}

#[derive(Debug, Default, Clone)]
struct RawInputPositions {
    task: u32,
    human: u32,
    assistant: u32,
}

impl RawInputPositions {
    fn record(&mut self, seq: u32, source: u8) {
        match source {
            USER_INPUT => {
                self.task = self.task.max(seq);
                self.human = self.human.max(seq);
            }
            AGENT_MESSAGE | A2A_MESSAGE => self.task = self.task.max(seq),
            ASSISTANT => self.assistant = self.assistant.max(seq),
            _ => {}
        }
    }
}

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
    indexed_compactions: Vec<Compaction>,
    raw_input: RawInputPositions,
}

impl HistoryIndex {
    #[must_use]
    pub fn compaction_guard(&self, id: &[u16], action: u32) -> u32 {
        compaction_guard(self.compactions.get(id), action)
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
        compaction_outcome(self.compactions.get(id), flags)
    }

    /// Resolve a guard, commit a step, or finish a compaction by its host-local handle.
    pub fn compaction_step(&mut self, handle: u32, operation: u32, flags: u32) -> u32 {
        let Ok(index) = usize::try_from(handle) else {
            return 1;
        };
        if operation == RECORD_START && index == self.indexed_compactions.len() {
            self.indexed_compactions.push(Compaction::default());
            return 0;
        }
        let current = self.indexed_compactions.get_mut(index);
        match operation {
            START | SUMMARY | END => compaction_guard(current.as_deref(), operation),
            RECORD_SUMMARY => {
                if let Some(state) = current
                    && compaction_guard(Some(state), SUMMARY) == 0
                {
                    state.summary = true;
                }
                0
            }
            FINISH => {
                let outcome = compaction_outcome(current.as_deref(), flags);
                if outcome == 0
                    && let Some(state) = current
                {
                    state.ended = true;
                }
                outcome
            }
            _ => 0,
        }
    }

    /// Return the first unknown target's zero-based input position, or -1.
    /// Zero is a host sentinel for a sparse JS array hole.
    #[must_use]
    pub fn first_invisible(&self, targets: &[u32], skip_zero: bool) -> f64 {
        self.invisible(targets, skip_zero)
            .map_or(-1.0, |(index, _)| u32::try_from(index).map_or(f64::INFINITY, f64::from))
    }

    fn invisible(&self, targets: &[u32], skip_zero: bool) -> Option<(usize, u32)> {
        targets
            .iter()
            .copied()
            .enumerate()
            .find(|(_, target)| (!skip_zero || *target != 0) && !self.visible.contains(target))
    }

    pub(crate) fn missing_message(&self, targets: &[u32]) -> Option<u32> {
        self.invisible(targets, false).map(|(_, target)| target)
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
        self.remove_positions(targets.iter().copied());
    }

    pub(crate) fn remove_positions(&mut self, targets: impl Iterator<Item = u32>) {
        for target in targets {
            self.visible.remove(&target);
        }
    }

    pub fn record_message(&mut self, seq: u32) {
        if seq != 0 {
            self.visible.insert(seq);
        }
    }

    pub fn record_messages(&mut self, seqs: &[u32]) {
        self.visible.extend(seqs.iter().copied().filter(|seq| *seq != 0));
    }

    /// Merge the task input in a raw journal suffix and decide against an exclusive cutoff.
    /// The start is a zero-based journal position and the stored sequence is one-based.
    pub fn record_user_input_range(&mut self, start: u32, sources: &[u8], cutoff: u32) -> Option<bool> {
        self.record_raw_input_range(start, sources)?;
        Some(self.task_changed_since(cutoff))
    }

    /// Merge raw journal positions and check whether the most recent human input was answered.
    pub fn record_terminal_input_range(&mut self, start: u32, sources: &[u8], complete_prefix: bool) -> Option<u32> {
        self.record_raw_input_range(start, sources)?;
        Some(self.terminal_input_state(complete_prefix))
    }

    fn record_raw_input_range(&mut self, start: u32, sources: &[u8]) -> Option<()> {
        if !sources.is_ascii() {
            return None;
        }
        let mut seq = start.checked_add(u32::try_from(sources.len()).ok()?)?;
        for &source in sources.iter().rev() {
            // The task position is at least the human position. No earlier code can advance any position.
            if seq <= self.raw_input.human.min(self.raw_input.assistant) {
                break;
            }
            self.raw_input.record(seq, source);
            seq -= 1;
        }
        Some(())
    }

    #[must_use]
    pub fn task_changed_since(&self, seq: u32) -> bool {
        self.raw_input.task > seq
    }

    #[must_use]
    pub fn terminal_input_state(&self, complete_prefix: bool) -> u32 {
        let RawInputPositions { human, assistant, .. } = self.raw_input;
        let state = if !complete_prefix && (human == 0 || assistant == 0) {
            TerminalInputState::Unknown
        } else if human > assistant {
            TerminalInputState::Unanswered
        } else {
            TerminalInputState::Answered
        };
        state as u32
    }
}

fn compaction_guard(state: Option<&Compaction>, action: u32) -> u32 {
    match (state, action) {
        (None, START) => 0,
        (None, _) => MISSING,
        (Some(_), START) => DUPLICATE_START,
        (Some(state), SUMMARY) if state.summary => DUPLICATE_SUMMARY,
        (Some(state), SUMMARY) if state.ended => AFTER_END,
        (Some(state), END) if state.ended => DUPLICATE_END,
        _ => 0,
    }
}

fn compaction_outcome(state: Option<&Compaction>, flags: u32) -> u32 {
    let has_summary = state.is_some_and(|state| state.summary);
    match flags & COMPLETED != 0 {
        true if !has_summary => NO_SUMMARY,
        true if flags & HAS_ERROR != 0 => UNEXPECTED_ERROR,
        false if flags & HAS_METRICS != 0 => FAILED_WITH_METRICS,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        COMPLETED, END, FINISH, HAS_ERROR, HAS_METRICS, HistoryIndex, RECORD_START, RECORD_SUMMARY, START, SUMMARY,
    };

    #[test]
    fn compaction_handles_enforce_order_and_fork_independently() {
        let mut index = HistoryIndex::default();
        assert_eq!(index.compaction_step(0, SUMMARY, 0), 1);
        assert_eq!(index.compaction_step(0, RECORD_START, 0), 0);
        assert_eq!(index.compaction_step(0, START, 0), 2);
        assert_eq!(index.compaction_step(0, FINISH, COMPLETED | HAS_ERROR), 1);

        let mut fork = index.clone();
        assert_eq!(fork.compaction_step(0, RECORD_SUMMARY, 0), 0);
        assert_eq!(fork.compaction_step(0, FINISH, COMPLETED | HAS_ERROR), 2);
        assert_eq!(fork.compaction_step(0, FINISH, HAS_METRICS), 3);
        assert_eq!(fork.compaction_step(0, END, 0), 0);
        assert_eq!(fork.compaction_step(0, FINISH, COMPLETED), 0);
        assert_eq!(fork.compaction_step(0, END, 0), 5);
        assert_eq!(fork.compaction_step(0, SUMMARY, 0), 3);
        assert_eq!(index.compaction_step(0, SUMMARY, 0), 0);
    }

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
    fn only_task_input_sources_advance_the_raw_watermark() {
        let mut index = HistoryIndex::default();
        assert_eq!(index.record_user_input_range(0, &[0, 127], 0), Some(false));

        for (seq, source) in [(3, 1), (7, 2), (11, 3)] {
            assert_eq!(index.record_user_input_range(seq - 1, &[source], seq), Some(false));
            assert!(index.task_changed_since(seq - 1));
        }

        assert_eq!(index.record_user_input_range(9, &[1], 10), Some(true));
        assert_eq!(index.record_user_input_range(11, &[0], 10), Some(true));
        assert!(index.task_changed_since(10));
        assert!(!index.task_changed_since(11));
    }

    #[test]
    fn task_watermark_forks_independently_of_surface_changes() {
        let mut index = HistoryIndex::default();
        index.record_messages(&[4, 5]);
        assert_eq!(index.record_user_input_range(4, &[1], 5), Some(false));

        let mut fork = index.clone();
        fork.remove_range(4, 5);
        assert!(!fork.has_visible_in_range(4, 5));
        assert!(fork.task_changed_since(4));
        assert!(!fork.task_changed_since(5));

        assert_eq!(fork.record_user_input_range(u32::MAX - 1, &[3], u32::MAX), Some(false));
        assert!(fork.task_changed_since(u32::MAX - 1));
        assert!(!fork.task_changed_since(u32::MAX));
        assert!(!index.task_changed_since(5));
    }

    #[test]
    fn raw_input_batches_keep_the_latest_valid_sequence() {
        let mut index = HistoryIndex::default();
        assert_eq!(index.record_user_input_range(5, &[], 0), Some(false));
        assert_eq!(index.record_user_input_range(5, &[1, 0, 2, 3, 0, 127], 8), Some(true));
        assert_eq!(index.record_user_input_range(11, &[0, 0], 9), Some(false));
        assert_eq!(index.record_user_input_range(0, &[3], 8), Some(true));
        assert!(!index.task_changed_since(9));
    }

    #[test]
    fn raw_input_batch_overflow_does_not_change_the_watermark() {
        let mut index = HistoryIndex::default();
        assert_eq!(index.record_user_input_range(u32::MAX - 1, &[1, 0], 0), None);
        assert!(!index.task_changed_since(0));
        assert_eq!(
            index.record_user_input_range(u32::MAX - 1, &[1], u32::MAX - 1),
            Some(true)
        );
        assert_eq!(index.record_user_input_range(u32::MAX, &[], u32::MAX), Some(false));
    }

    #[test]
    fn non_ascii_input_batches_are_rejected_before_recording() {
        let mut index = HistoryIndex::default();
        assert_eq!(index.record_user_input_range(0, "\u{00E9}\u{0001}".as_bytes(), 0), None);
        assert_eq!(index.record_user_input_range(0, &[1, u8::MAX], 0), None);
        assert!(!index.task_changed_since(0));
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

#[cfg(test)]
mod raw_input_tests;
