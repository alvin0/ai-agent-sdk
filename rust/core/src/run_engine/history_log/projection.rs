//! Apply the binding's projection plan to an arbitrary slice of an application journal.
use super::{HistoryEntry, HistorySurfaceNode, Operation, Sequence};
use crate::{
    history::replay::{Replacement, ReplayRow, project},
    model::Message,
};
use std::sync::Arc;

fn number(seq: Sequence) -> f64 {
    f64::from(seq.value())
}

fn replay_row(entry: &HistoryEntry) -> ReplayRow {
    let replacement = match &entry.surface_op {
        Operation::Append(_) => None,
        Operation::Replace(op) => Some(Replacement {
            from: number(op.from),
            to: number(op.to),
            targets: op
                .targets
                .as_ref()
                .map(|targets| targets.iter().copied().map(number).collect()),
        }),
    };
    ReplayRow {
        seq: number(entry.seq),
        message: entry.event.message().is_some(),
        replacement,
    }
}

fn projection(entries: &[HistoryEntry]) -> impl Iterator<Item = HistorySurfaceNode<'_>> {
    let rows: Vec<_> = entries.iter().map(replay_row).collect();
    project(&rows).into_iter().filter_map(|position| {
        let entry = entries.get(position)?;
        Some(HistorySurfaceNode {
            seq: entry.seq,
            message: entry.event.message()?,
        })
    })
}

/// Project a journal slice in model order, retaining the original sequence numbers.
/// Earlier entries outside the slice are absent. An empty slice produces an empty surface.
pub fn project_history_surface(entries: &[HistoryEntry]) -> Vec<HistorySurfaceNode<'_>> {
    projection(entries).collect()
}

/// Return shared messages for the supplied entries only, without repairing unfinished tool calls.
/// Use [super::History::messages] to iterate over the full journal without rebuilding its index.
pub fn project_messages(entries: &[HistoryEntry]) -> Vec<Arc<Message>> {
    projection(entries).map(|node| node.message.clone()).collect()
}
