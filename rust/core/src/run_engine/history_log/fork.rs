//! Incrementally retain the last prefix with no outstanding tool result.
use super::{HistoryEvent, HistoryLog, Row, WireFault, Write};
use crate::run_engine::injected::Queue;
use std::{collections::HashSet, sync::Arc};

#[derive(Default)]
pub(super) struct CompletedPrefix {
    through: u32,
    /// The rows that a fork took from another log.
    inherited: usize,
    pending: HashSet<String>,
}

impl CompletedPrefix {
    pub(super) fn append(&mut self, rows: &[Row<HistoryEvent>]) {
        for row in rows {
            self.update(row);
        }
    }

    fn update(&mut self, row: &Row<HistoryEvent>) {
        match &row.event {
            HistoryEvent::ToolCall { call_id, .. } => {
                self.pending.insert(call_id.clone());
            }
            HistoryEvent::ToolResult { call_id, .. } => {
                self.pending.remove(call_id);
            }
            HistoryEvent::Assistant { message, .. } => {
                self.pending.extend(message.content.iter().filter_map(|block| {
                    (block.kind == "tool-call")
                        .then(|| block.fields.get("id")?.as_str().map(str::to_owned))
                        .flatten()
                }));
            }
            _ => (),
        }
        let interrupted = matches!(
            &row.event,
            HistoryEvent::Assistant {
                interrupted: Some(true),
                ..
            }
        );
        if self.pending.is_empty() && !interrupted {
            self.through = row.seq.value();
        }
    }
}

impl HistoryLog {
    /// The first request of a person, as its last rewrite has it.
    pub(in crate::run_engine) fn first_request(&self) -> Option<&crate::model::Message> {
        let mut found = None;
        for row in self.entries.rows() {
            let HistoryEvent::User { message } = &row.event else {
                continue;
            };
            if super::human_input(message) && found.is_none_or(|(seq, _)| row.surface_op.rewrites() == Some(seq)) {
                found = Some((row.seq, message));
            }
        }
        found.map(|(_, message): (_, &Arc<crate::model::Message>)| message.as_ref())
    }

    /// Go on where this conversation is now. A message that waits for the end of a tool call comes too late.
    pub(in crate::run_engine) fn inherit(&mut self, source: &Self, waiting: &Queue) -> Result<(), WireFault> {
        self.inherit_completed(source)?;
        if source.completed.through as usize == source.entries.rows().len() {
            let input = |message: &Arc<crate::model::Message>| HistoryEvent::User {
                message: Arc::clone(message),
            };
            self.append(waiting.entries().iter().map(input).collect())?;
            self.completed.inherited = self.entries.rows().len();
        }
        Ok(())
    }

    pub(in crate::run_engine) fn inherit_completed(&mut self, source: &Self) -> Result<(), WireFault> {
        let replay = source
            .entries
            .rows()
            .get(..source.completed.through as usize)
            .ok_or(WireFault::Run(super::Fault::InvalidHistorySnapshot))?;
        let writes = replay
            .iter()
            .map(|row| Write {
                event: row.event.clone(),
                surface_op: row.surface_op.clone(),
            })
            .collect();
        self.append_rows(writes, (false, None), super::transactions::Origin::Replay(replay))?;
        self.completed.inherited = self.entries.rows().len();
        Ok(())
    }

    /// The messages that a forked worker received itself before its start.
    pub(in crate::run_engine) fn received(&self) -> Vec<Arc<crate::model::Message>> {
        let rows = self.entries.rows().iter().skip(self.completed.inherited);
        rows.filter_map(|row| match &row.event {
            HistoryEvent::User { message } => Some(Arc::clone(message)),
            _ => None,
        })
        .collect()
    }
}
