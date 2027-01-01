//! Typed history capacity and publication. A queued item keeps its validated byte size.
mod caller;
pub(super) mod captured;
pub(in crate::run_engine) mod cursor;
mod fork;
mod generated_images;
mod identifiers;
mod images;
mod order;
mod projection;
pub use projection::{project_history_surface, project_messages};
mod queued;
mod restored;
mod standalone;
pub use standalone::{History, HistoryWrite};
mod surface_store;
mod transactions;

use super::{
    Fault, HistoryEvent,
    history_surface::{Operation, Sequence},
    wire::WireFault,
};
use crate::history::HistoryIndex;
use identifiers::HistoryIdentifiers;
pub(in crate::run_engine) use images::Images;
pub(in crate::run_engine) use order::Full;
pub(super) use queued::{HeldInput, WithQueue};
pub use restored::Checkpoint;
pub(super) use restored::Restored;
use serde::Serialize;
use serde_json::Value;
use surface_store::SurfaceStore;
pub(super) use surface_store::{Row, Write};
pub(super) use transactions::ReservedInputs;

pub(super) use crate::history::storage::{HistoryLimits as LimitsInput, Resolved as Limits};
pub use transactions::EntryView as HistorySurfaceNode;
/// A committed conversation entry. Sequence numbers never change.
pub type HistoryEntry = Row<HistoryEvent>;

impl HistoryLog {
    pub(in crate::run_engine) fn views(&self) -> impl DoubleEndedIterator<Item = &HistoryEntry> {
        self.entries.rows().iter()
    }
}

impl TryFrom<LimitsInput> for Limits {
    type Error = Fault;
    fn try_from(input: LimitsInput) -> Result<Self, Fault> {
        input.resolve().map_err(|_| Fault::InvalidHistoryLimits)
    }
}

pub(super) struct Pending {
    event: HistoryEvent,
    bytes: u64,
}

pub(super) struct HistoryLog {
    pub(super) caller: Option<u32>,
    limits: Limits,
    retention: Option<Box<images::Policy>>,
    entries: SurfaceStore<HistoryEvent>,
    bytes: u64,
    index: HistoryIndex,
    identifiers: HistoryIdentifiers,
    completed: fork::CompletedPrefix,
    human_turns: u32,
}

#[derive(Serialize)]
pub(super) struct Snapshot<'a> {
    pub(super) version: u8,
    pub(super) entries: &'a [Row<HistoryEvent>],
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry<'a> {
    seq: u64,
    event: &'a HistoryEvent,
    surface_op: &'a super::history_surface::Operation,
}

impl<'a> Snapshot<'a> {
    pub(super) fn message_ancestry(&self, start: Sequence) -> impl Iterator<Item = &'a crate::model::Message> {
        let mut prior = Some(start);
        let rows = self.entries;
        std::iter::from_fn(move || {
            let sequence = prior.take()?;
            let row = rows.get(usize::try_from(sequence.value().checked_sub(1)?).ok()?)?;
            prior = match &row.surface_op {
                Operation::Replace(replacement) => replacement.singleton_target().filter(|target| *target < sequence),
                Operation::Append(_) => None,
            };
            row.event.message().map(AsRef::as_ref)
        })
    }

    pub(in crate::run_engine) fn after(&self, offset: usize) -> Option<&'a [Row<HistoryEvent>]> {
        self.entries.get(offset..)
    }
}

impl HistoryLog {
    // Reuse the already admitted width for a full export. Incremental
    // publications must never reserve for the entire prefix.
    pub(super) fn encoded_capacity(&self) -> usize {
        usize::try_from(self.bytes).unwrap_or_default()
    }

    pub(super) fn new(limits: LimitsInput) -> Result<Self, Fault> {
        Ok(Self::empty(Limits::try_from(limits)?))
    }

    fn empty(limits: Limits) -> Self {
        Self {
            caller: None,
            limits,
            retention: None,
            entries: SurfaceStore::default(),
            bytes: 0,
            index: HistoryIndex::default(),
            identifiers: HistoryIdentifiers::default(),
            completed: fork::CompletedPrefix::default(),
            human_turns: 0,
        }
    }

    /// Adopt pre-run entries under the final worker's configured history limits.
    pub(super) fn take_before_start(&mut self, source: &mut Self) -> Result<(), WireFault> {
        if self.limits == source.limits {
            std::mem::swap(self, source);
            return Ok(());
        }
        self.inherit_completed(source)
    }

    fn prepare(&self, event: HistoryEvent, seq: u64) -> Result<Pending, WireFault> {
        let bytes = self.entry_size(&event, seq, (&super::history_surface::Operation::default(), &None))?;
        Ok(Pending { event, bytes })
    }

    fn entry_size(
        &self,
        event: &HistoryEvent,
        seq: u64,
        (surface_op, order): (&super::history_surface::Operation, &order::Order),
    ) -> Result<u64, WireFault> {
        Self::measure(event, seq, (surface_op, order), self.limits.entry_bytes)
    }

    fn admit_size(&self, bytes: u64, size: u64) -> Result<u64, WireFault> {
        if crate::history::storage::entry_too_large(size, self.limits.entry_bytes) {
            return Err(WireFault::Run(Fault::HistoryEntryBytes {
                limit: self.limits.entry_bytes,
            }));
        }
        let total = bytes.saturating_add(size);
        if total > self.limits.bytes {
            return Err(WireFault::Run(Fault::HistoryBytes {
                limit: self.limits.bytes,
            }));
        }
        Ok(total)
    }

    fn measure(
        event: &HistoryEvent,
        seq: u64,
        (surface_op, order): (&Operation, &order::Order),
        limit: u64,
    ) -> Result<u64, WireFault> {
        let entry = Entry { seq, event, surface_op };
        let width = if order::has_extensions(order) {
            super::wire::message_bytes(&order::Record(entry, order))?
        } else {
            super::wire::message_bytes(&entry)?
        };
        let bytes = u64::try_from(width).map_err(|_| WireFault::Run(Fault::HistoryEntryBytes { limit }))?;
        if bytes > limit {
            return Err(WireFault::Run(Fault::HistoryEntryBytes { limit }));
        }
        Ok(bytes)
    }

    /// The number of the entry that comes next, as messages of errors count it.
    pub(super) fn next_entry(&self) -> usize {
        self.entries.rows().len().saturating_add(1)
    }

    pub(super) fn stage_one(&self, event: HistoryEvent) -> Result<Pending, WireFault> {
        self.identifiers
            .scan([&event])
            .map_err(|message| WireFault::Run(Fault::InvalidHistoryContent { message }))?;
        let index = u64::try_from(self.entries.rows().len()).map_err(|_| WireFault::Run(Fault::IdExhausted))?;
        let seq = index.checked_add(1).ok_or(WireFault::Run(Fault::IdExhausted))?;
        if self.drops_images() {
            let bytes = self.trial([event.clone()])?;
            return Ok(Pending { event, bytes });
        }
        let pending = self.prepare(event, seq)?;
        self.check([pending.bytes]).map_err(WireFault::Run)?;
        Ok(pending)
    }

    fn check(&self, pending: impl IntoIterator<Item = u64>) -> Result<(u32, u64), Fault> {
        let mut entries = u64::try_from(self.entries.rows().len()).map_err(|_| Fault::IdExhausted)?;
        let mut bytes = self.bytes;
        for size in pending {
            entries = entries.saturating_add(1);
            if entries > self.limits.entries {
                return Err(Fault::HistoryEntries {
                    limit: self.limits.entries,
                });
            }
            bytes = bytes.saturating_add(size);
            if bytes > self.limits.bytes {
                return Err(Fault::HistoryBytes {
                    limit: self.limits.bytes,
                });
            }
        }
        let entries = u32::try_from(entries).map_err(|_| Fault::IdExhausted)?;
        Ok((entries, bytes))
    }

    pub(super) fn snapshot(&self) -> Snapshot<'_> {
        Snapshot {
            version: 1,
            entries: self.entries.rows(),
        }
    }

    fn commit_tallies(&mut self, (entries, bytes): (u32, u64), rows: &[Row<HistoryEvent>]) -> Result<(), Fault> {
        let count = u32::try_from(rows.len()).map_err(|_| Fault::IdExhausted)?;
        let start = entries.checked_sub(count).ok_or(Fault::IdExhausted)?;
        let sources = rows.iter().map(|row| source(&row.event)).collect::<Vec<_>>();
        self.index
            .record_terminal_input_range(start, &sources, true)
            .ok_or(Fault::IdExhausted)?;
        let humans = rows.iter().filter(|row| self.new_human_input(row, rows)).count();
        self.human_turns = self
            .human_turns
            .saturating_add(u32::try_from(humans).unwrap_or(u32::MAX));
        self.completed.append(rows);
        self.bytes = bytes;
        Ok(())
    }

    fn new_human_input(&self, row: &Row<HistoryEvent>, staged: &[Row<HistoryEvent>]) -> bool {
        if !matches!(&row.event, HistoryEvent::User { message } if human_input(message)) {
            return false;
        }
        let super::history_surface::Operation::Replace(target) = &row.surface_op else {
            return true;
        };
        let Some(previous) = target.singleton_target().filter(|target| *target < row.seq) else {
            return true;
        };
        let pending = || {
            let offset = previous.value().checked_sub(staged.first()?.seq.value())?;
            staged.get(usize::try_from(offset).ok()?).map(|item| &item.event)
        };
        !self
            .event_at(previous)
            .or_else(pending)
            .is_some_and(|event| matches!(event, HistoryEvent::User { message } if human_input(message)))
    }

    pub(super) fn turn_with(&self, input: Option<&crate::model::Message>) -> u32 {
        self.human_turns
            .saturating_add(u32::from(input.is_some_and(human_input)))
            .max(1)
    }

    /// The tool results that no reply and no input of a person has followed.
    pub(super) fn recent_tool_results(&self) -> Vec<String> {
        let mut recent = Vec::new();
        for row in self.entries.rows().iter().rev() {
            match &row.event {
                HistoryEvent::Assistant { .. } => break,
                HistoryEvent::User { message } if human_input(message) => break,
                HistoryEvent::ToolResult { call_id, .. } => recent.push(call_id.clone()),
                _ => {}
            }
        }
        recent.reverse();
        recent
    }

    pub(super) fn has_unanswered_input(&self) -> bool {
        self.messages()
            .rev()
            .find_map(|message| {
                let source = message.extra.get("source");
                let app = source
                    .and_then(|value| value.get("kind"))
                    .and_then(serde_json::Value::as_str)
                    == Some("app");
                let producer = source
                    .and_then(|value| value.get("producer"))
                    .and_then(serde_json::Value::as_str);
                crate::session::outstanding_message(app, message.role == "user", producer)
            })
            .unwrap_or(false)
    }
}

pub(super) fn human_input(message: &crate::model::Message) -> bool {
    message
        .extra
        .get("source")
        .and_then(|source| source.get("kind"))
        .and_then(Value::as_str)
        == Some("user")
}

fn source(event: &HistoryEvent) -> u8 {
    match event {
        HistoryEvent::Assistant { .. } => 4,
        HistoryEvent::User { message } => {
            let source = message.extra.get("source");
            match source.and_then(|source| source.get("kind")).and_then(Value::as_str) {
                Some("user") => 1,
                Some("agent-message") => 2,
                Some("a2a-message") => 3,
                Some("app") => match source.and_then(|source| source.get("producer")).and_then(Value::as_str) {
                    Some("turn-interrupted") => 4,
                    _ => 0,
                },
                _ => 0,
            }
        }
        HistoryEvent::ToolCall { .. }
        | HistoryEvent::ToolResult { .. }
        | HistoryEvent::CompactionStart { .. }
        | HistoryEvent::CompactionPrune { .. }
        | HistoryEvent::CompactionSummary(_)
        | HistoryEvent::CompactionEnd(_) => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::{Fault, HistoryEvent, HistoryLog, LimitsInput, WireFault};
    use crate::model::{ContentBlock, ExtraFields, Message};
    use serde_json::json;

    fn user(id: &str, content: &str) -> HistoryEvent {
        HistoryEvent::User {
            message: std::sync::Arc::new(Message {
                role: "user".into(),
                content: vec![ContentBlock {
                    kind: "text".into(),
                    fields: ExtraFields::from_iter([("text".into(), json!(content))]),
                }],
                extra: ExtraFields::from_iter([("id".into(), json!(id)), ("source".into(), json!({ "kind": "user" }))]),
            }),
        }
    }

    #[test]
    fn oversized_rows_never_commit_a_prefix() -> Result<(), WireFault> {
        for oversized in [256, 1024, 4096] {
            let mut log = HistoryLog::new(LimitsInput {
                max_entries: Some(8),
                max_entry_bytes: Some(192),
                max_bytes: Some(1024),
            })
            .map_err(WireFault::Run)?;
            assert!(matches!(
                log.append(vec![user("first", "short"), user("second", &"é".repeat(oversized))]),
                Err(WireFault::Run(Fault::HistoryEntryBytes { limit: 192 }))
            ));
            assert_eq!(log.snapshot().entries.len(), 0);
            assert!(!log.has_unanswered_input());
            assert_eq!(log.append(vec![user("first", "first")])?, 1);
            assert!(log.has_unanswered_input());
        }
        Ok(())
    }
}
