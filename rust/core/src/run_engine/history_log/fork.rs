//! Incrementally retain the last prefix with no outstanding tool result.
use super::{HistoryEvent, HistoryLog, Row, WireFault, Write};
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct CompletedPrefix {
    through: u32,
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
        Ok(())
    }
}
