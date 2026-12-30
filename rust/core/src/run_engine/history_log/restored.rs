//! Restore a checked checkpoint into the Rust transcript.
use super::{Fault, HistoryEvent, HistoryLog, WireFault, Write};
use super::{
    order::{HostWrite, Shapes, Stored},
    transactions::Origin,
};
use crate::run_engine::history_surface::Operation;
use crate::{history::content::validate_stored, io::bridge::policy::Fault as HistoryFault, model::Message};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::collections::HashSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::run_engine) struct Restored {
    version: u8,
    entries: Rows,
}

// Wire entries keep their original key order. The Rust SDK can supply the same rows directly.
#[derive(Deserialize)]
#[serde(from = "Vec<Box<RawValue>>")]
enum Rows {
    Wire(Vec<Box<RawValue>>),
    Typed(Vec<Row>),
}

impl From<Vec<Box<RawValue>>> for Rows {
    fn from(rows: Vec<Box<RawValue>>) -> Self {
        Self::Wire(rows)
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
/// Serializable, versioned history with no external resources.
pub struct Checkpoint {
    version: u8,
    entries: Vec<Row>,
}

impl Checkpoint {
    pub(super) fn check_length(&self, limit: u64) -> Result<(), crate::run_engine::agent::Error> {
        let count = u64::try_from(self.entries.len()).unwrap_or(u64::MAX);
        crate::history::storage::snapshot_length(count, limit)
            .map_err(|e| crate::run_engine::agent::Error::limit("HISTORY_LIMIT", e.message))
    }
}

impl From<Checkpoint> for Restored {
    fn from(value: Checkpoint) -> Self {
        Self {
            version: value.version,
            entries: Rows::Typed(value.entries),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Row {
    seq: u64,
    event: HistoryEvent,
    surface_op: Operation,
}

impl HistoryLog {
    pub(super) fn preflight_images(&self, snapshot: &Checkpoint) -> Result<(), WireFault> {
        let budget = Self::empty(self.limits.before_pruning());
        let mut total = 0;
        for row in &snapshot.entries {
            let size = budget.entry_size(&row.event, row.seq, &row.surface_op)?;
            total = budget.admit_size(total, size)?;
        }
        Ok(())
    }

    pub(in crate::run_engine) fn owned_checkpoint(
        &self,
        waiting: &crate::run_engine::injected::Queue,
    ) -> Result<Checkpoint, WireFault> {
        let mut entries: Vec<_> = self
            .entries
            .rows()
            .iter()
            .map(|row| Row {
                seq: u64::from(row.seq.value()),
                event: row.event.clone(),
                surface_op: row.surface_op.clone(),
            })
            .collect();
        let base = u64::try_from(entries.len()).map_err(|_| WireFault::Run(Fault::IdExhausted))?;
        for (message, offset) in waiting.entries().iter().zip(1_u64..) {
            let seq = base.checked_add(offset).ok_or(WireFault::Run(Fault::IdExhausted))?;
            let event = HistoryEvent::User {
                message: message.clone(),
            };
            entries.push(Row {
                seq,
                event,
                surface_op: Operation::default(),
            });
        }
        Ok(Checkpoint { version: 1, entries })
    }

    pub(super) fn restore_application(&mut self, snapshot: Checkpoint) -> Result<(), WireFault> {
        if snapshot.version != 1 {
            return Err(WireFault::Run(Fault::InvalidHistorySnapshot));
        }
        self.restore_typed(snapshot.entries, Origin::Application)
    }

    fn restore_typed(&mut self, rows: Vec<Row>, origin: Origin<'_>) -> Result<(), WireFault> {
        let mut staged = Vec::with_capacity(rows.len());
        for (row, expected) in rows.into_iter().zip(1_u64..) {
            if row.seq != expected {
                return Err(WireFault::Run(Fault::InvalidHistorySnapshot));
            }
            staged.push(Write {
                event: row.event,
                surface_op: row.surface_op,
            });
        }
        self.restore_writes(staged, origin)
    }

    fn restore_writes(&mut self, staged: Vec<Write<HistoryEvent>>, origin: Origin<'_>) -> Result<(), WireFault> {
        // Application writes use the same per-entry checks on replay and append.
        if !matches!(origin, Origin::Application) {
            validate(staged.iter().filter_map(|row| row.event.message().map(AsRef::as_ref)))?;
        }
        self.append_rows(staged, (false, None), origin)?;
        Ok(())
    }
}

impl HistoryLog {
    pub(in crate::run_engine) fn append_host(&mut self, input: &str) -> Result<&[super::Row<HistoryEvent>], WireFault> {
        let mut shapes = Shapes::default();
        let encoded = crate::js_json_utf16::encode(input);
        let rows: Vec<HostWrite> = serde_json::from_str(&encoded).map_err(|error| {
            // The public wire decoder defines diagnostics for malformed input.
            WireFault::Input(
                serde_json::from_str::<Vec<Write<HistoryEvent>>>(&encoded)
                    .err()
                    .unwrap_or(error),
            )
        })?;
        let (writes, orders) = rows
            .into_iter()
            .map(|row| (row.write, shapes.intern(row.shape)))
            .unzip();
        self.append_rows(writes, (false, None), Origin::Host(orders))
    }

    pub(in crate::run_engine) fn restore(
        &mut self,
        restored: Restored,
    ) -> Result<Vec<std::sync::Arc<Message>>, WireFault> {
        self.restore_entries(restored)?;
        Ok(self.messages().cloned().collect())
    }

    pub(in crate::run_engine) fn restore_entries(&mut self, restored: Restored) -> Result<(), WireFault> {
        if restored.version != 1 || !self.entries.rows().is_empty() {
            return Err(WireFault::Run(Fault::InvalidHistorySnapshot));
        }
        let entries = match restored.entries {
            Rows::Typed(entries) => return self.restore_typed(entries, Origin::New),
            Rows::Wire(entries) => entries,
        };
        let mut shapes = Shapes::default();
        let mut staged = Vec::with_capacity(entries.len());
        let mut orders = Vec::with_capacity(entries.len());
        for (row, expected) in entries.into_iter().zip(1_u64..) {
            let entry: Stored = serde_json::from_str(row.get())
                .map_err(|error| WireFault::Input(serde_json::from_str::<Row>(row.get()).err().unwrap_or(error)))?;
            if entry.seq != expected {
                return Err(WireFault::Run(Fault::InvalidHistorySnapshot));
            }
            staged.push(entry.write);
            orders.push(shapes.intern(entry.shape));
        }
        self.restore_writes(staged, Origin::Host(orders))
    }
}

fn validate<'a>(messages: impl IntoIterator<Item = &'a Message>) -> Result<(), WireFault> {
    let mut ids = HashSet::new();
    for (index, message) in messages.into_iter().enumerate() {
        validate_stored(message, &format!("history message {}", index + 1), &mut |kind, id| {
            if ids.insert((kind.to_owned(), id.to_owned())) {
                Ok(())
            } else {
                Err(HistoryFault::new("TypeError", format!("duplicate {kind} id '{id}'")))
            }
        })
        .map_err(|failure| {
            WireFault::Run(Fault::InvalidHistoryContent {
                message: failure.message,
            })
        })?;
    }
    Ok(())
}
