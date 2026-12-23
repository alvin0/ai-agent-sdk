//! Restore a checked checkpoint into the Rust transcript.
use super::{Fault, HistoryEvent, HistoryLog, WireFault, Write};
use super::{
    order::{HostWrite, Shapes, Stored},
    transactions::Origin,
};
use crate::run_engine::history_surface::Operation;
use crate::{history::content::validate_stored, io::bridge::policy::Fault as HistoryFault, model::Message};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::collections::HashSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::run_engine) struct Restored {
    version: u8,
    entries: Vec<Box<RawValue>>,
}

// Only used to retain the original decoder's malformed-row diagnostics.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Row {
    #[serde(rename = "seq")]
    _seq: u64,
    #[serde(rename = "event")]
    _event: HistoryEvent,
    #[serde(rename = "surfaceOp")]
    _surface_op: Operation,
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
        let mut shapes = Shapes::default();
        let mut staged = Vec::with_capacity(restored.entries.len());
        let mut orders = Vec::with_capacity(restored.entries.len());
        for (row, expected) in restored.entries.into_iter().zip(1_u64..) {
            let entry: Stored = serde_json::from_str(row.get())
                .map_err(|error| WireFault::Input(serde_json::from_str::<Row>(row.get()).err().unwrap_or(error)))?;
            if entry.seq != expected {
                return Err(WireFault::Run(Fault::InvalidHistorySnapshot));
            }
            staged.push(entry.write);
            orders.push(shapes.intern(entry.shape));
        }
        validate(staged.iter().filter_map(|row| row.event.message().map(AsRef::as_ref)))?;
        self.append_rows(staged, (false, None), Origin::Host(orders))?;
        Ok(())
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
