//! Incrementally retain the last prefix with no outstanding tool result.
use super::{HistoryEvent, HistoryLog, Row, WireFault, Write};
use crate::run_engine::injected::Queue;
use std::sync::Arc;

#[derive(Default)]
pub(super) struct CompletedPrefix {
    progress: crate::history::prefix::Prefix<String>,
    /// The rows that a fork took from another log.
    inherited: usize,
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
                self.progress.called(call_id.clone());
            }
            HistoryEvent::ToolResult { call_id, .. } => {
                self.progress.resolved(call_id);
            }
            HistoryEvent::Assistant { message, .. } => {
                self.calls(message);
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
        self.progress.finish_row(row.seq.value(), interrupted);
    }

    fn calls(&mut self, message: &crate::model::Message) {
        for block in &message.content {
            if block.kind == "tool-call"
                && let Some(id) = block.fields.get("id").and_then(serde_json::Value::as_str)
            {
                self.progress.called(id.to_owned());
            }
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
            let Ok(user) = crate::memory::records::prompt::user_prompt(
                true,
                || Ok::<_, std::convert::Infallible>(message.role == "user"),
                || Ok(super::human_input(message)),
            );
            if user && found.is_none_or(|(seq, _)| row.surface_op.rewrites() == Some(seq)) {
                found = Some((row.seq, message));
            }
        }
        found.map(|(_, message): (_, &Arc<crate::model::Message>)| message.as_ref())
    }

    pub(super) fn completed_prefix(&self) -> Option<&[Row<HistoryEvent>]> {
        let end = usize::try_from(self.completed.progress.through()).ok()?;
        self.entries.rows().get(..end)
    }

    /// Go on where this conversation is now. A message that waits for the end of a tool call comes too late.
    pub(in crate::run_engine) fn inherit(&mut self, source: &Self, waiting: &Queue) -> Result<(), WireFault> {
        self.inherit_completed(source)?;
        if source
            .completed_prefix()
            .is_some_and(|rows| rows.len() == source.entries.rows().len())
        {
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
            .completed_prefix()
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
