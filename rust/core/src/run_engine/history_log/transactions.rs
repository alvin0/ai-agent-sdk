//! Stage capacity and visible history together, then publish the accepted rows once.
use super::{Fault, HistoryEvent, HistoryLog, Pending, Row, WireFault, Write, surface_store::Transaction};
use super::{Operation, identifiers::Claims};
use crate::model::Message;
use serde::Serialize;
use std::sync::Arc;

#[derive(Serialize)]
/// A currently visible journal message. Sequence order may differ from projection order.
pub struct EntryView<'a> {
    /// One-based original journal position.
    pub seq: super::super::history_surface::Sequence,
    /// Message at this position, shared with the journal.
    pub message: &'a Arc<Message>,
}

pub(in crate::run_engine) struct ReservedInputs<'a> {
    pub(in crate::run_engine) positions: std::ops::Range<usize>,
    pub(in crate::run_engine) queue: &'a crate::run_engine::injected::Queue,
}

pub(super) enum Origin<'a> {
    New,
    Application,
    Restored(Vec<super::order::Order>),
    Host(Vec<super::order::Order>),
    Replay(&'a [Row<HistoryEvent>]),
}

impl<'a> Origin<'a> {
    fn install_order(self, staged: &mut [Row<HistoryEvent>]) -> &'a [Row<HistoryEvent>] {
        match self {
            Origin::New | Origin::Application => &[],
            Origin::Host(orders) | Origin::Restored(orders) => {
                for (row, order) in staged.iter_mut().zip(orders) {
                    row.order = order;
                }
                &[]
            }
            Origin::Replay(rows) => {
                for (row, prior) in staged.iter_mut().zip(rows) {
                    row.order.clone_from(&prior.order);
                }
                rows
            }
        }
    }
}

struct Prepared {
    totals: (u32, u64),
    transaction: Transaction<HistoryEvent>,
    claims: Option<Claims>,
    images: Option<super::images::Changes>,
}

impl HistoryLog {
    // Trial admission counts the post-retention rows without publishing a deletion
    // or notifying the caller's journal before the run can start.
    pub(super) fn trial(&self, events: impl IntoIterator<Item = HistoryEvent>) -> Result<u64, WireFault> {
        let writes = events
            .into_iter()
            .map(|event| Write {
                event,
                surface_op: Default::default(),
            })
            .collect();
        self.prepare_rows(writes, (false, None), Origin::New)?
            .transaction
            .rows_mut()
            .last()
            .and_then(|row| row.validated_bytes)
            .map(std::num::NonZeroU64::get)
            .ok_or(WireFault::Run(Fault::InvalidHistorySnapshot))
    }

    pub(in crate::run_engine) fn append(&mut self, events: Vec<HistoryEvent>) -> Result<u32, WireFault> {
        let writes = events
            .into_iter()
            .map(|event| Write {
                event,
                surface_op: Default::default(),
            })
            .collect();
        let writes = self.offer(writes, None, false)?;
        self.append_rows(writes, (false, None), Origin::New)?;
        u32::try_from(self.entries.rows().len()).map_err(|_| WireFault::Run(Fault::IdExhausted))
    }

    pub(in crate::run_engine) fn append_checkpoint(
        &mut self,
        writes: Vec<Write<HistoryEvent>>,
        recheck: bool,
    ) -> Result<(), WireFault> {
        // An unrelated edit need not invalidate a paid summary. Run the same
        // atomic admission as an application append against the live surface.
        if recheck {
            let count = self.entries.rows().len().saturating_add(writes.len());
            let through = u32::try_from(count).map_err(|_| WireFault::Run(Fault::IdExhausted))?;
            super::standalone::check(self, &writes, through)?;
        }
        let writes = self.offer(writes, None, true)?;
        let orders = writes
            .iter()
            .map(|write| match &write.surface_op {
                Operation::Replace(_) => super::order::checkpoint(),
                Operation::Append(_) => None,
            })
            .collect();
        self.append_rows(writes, (false, None), Origin::Host(orders))
            .map(|_| ())
    }

    pub(in crate::run_engine) fn append_batch(
        &mut self,
        writes: Vec<Write<HistoryEvent>>,
    ) -> Result<&[Row<HistoryEvent>], WireFault> {
        let atomic = writes.len() > 1;
        let writes = self.offer(writes, None, atomic)?;
        self.append_rows(writes, (false, None), Origin::New)
    }

    pub(in crate::run_engine) fn append_session_rows(
        &mut self,
        writes: Vec<Write<HistoryEvent>>,
        reserved: Option<ReservedInputs<'_>>,
    ) -> Result<&[Row<HistoryEvent>], WireFault> {
        if self.caller.is_some() {
            let writes = self.offer(writes, reserved.map(|r| r.positions), false)?;
            return self.append_rows(writes, (true, None), Origin::New);
        }
        self.append_rows(writes, (true, reserved), Origin::New)
    }

    pub(super) fn append_rows(
        &mut self,
        writes: Vec<Write<HistoryEvent>>,
        (omit_images, reserved): (bool, Option<ReservedInputs<'_>>),
        origin: Origin<'_>,
    ) -> Result<&[Row<HistoryEvent>], WireFault> {
        let base = self.entries.rows().len();
        let Prepared {
            totals,
            transaction,
            claims,
            images,
        } = self.prepare_rows(writes, (omit_images, reserved), origin)?;
        self.commit_transaction(totals, transaction, claims)
            .map_err(WireFault::Run)?;
        if let Some(images) = images {
            self.publish_images(images);
        }
        self.entries
            .rows()
            .get(base..)
            .ok_or(WireFault::Run(Fault::InvalidHistorySnapshot))
    }

    fn prepare_rows(
        &self,
        writes: Vec<Write<HistoryEvent>>,
        (omit_images, reserved): (bool, Option<ReservedInputs<'_>>),
        origin: Origin<'_>,
    ) -> Result<Prepared, WireFault> {
        let base = self.entries.rows().len();
        let total = base
            .checked_add(writes.len())
            .and_then(|count| u64::try_from(count).ok())
            .ok_or(WireFault::Run(Fault::IdExhausted))?;
        if total > self.limits.entries {
            return Err(WireFault::Run(Fault::HistoryEntries {
                limit: self.limits.entries,
            }));
        }
        let entries = u32::try_from(total).map_err(|_| WireFault::Run(Fault::IdExhausted))?;
        let (mut transaction, claims) = self.stage_writes(writes, entries, &origin)?;
        // Install the caller order on the staged rows so pruning can invalidate
        // precisely the affected records before publication.
        let replay = origin.install_order(transaction.rows_mut());
        let mut bytes = self.bytes;
        let images = self.stage_images(transaction.rows_mut(), &mut bytes)?;
        let reserved = if images.is_some() { None } else { reserved };
        let mut reserved = reserved.map(|reserved| {
            let start = u64::try_from(base.saturating_add(reserved.positions.start)).unwrap_or(u64::MAX);
            (reserved.positions, reserved.queue.row_sizes(start.saturating_add(1)))
        });
        for (position, row) in transaction.rows_mut().iter_mut().enumerate() {
            let before = bytes;
            bytes = if images.is_none()
                && base == 0
                && let Some(size) = replay.get(position).and_then(|known| known.validated_bytes)
            {
                self.admit_size(bytes, size.get())?
            } else if let Some((positions, known)) = &mut reserved
                && positions.contains(&position)
            {
                let size = known.next().ok_or(WireFault::Run(Fault::InvalidHistorySnapshot))?;
                self.admit_reserved_size(row, bytes, size)?
            } else {
                self.admit_row_size(row, bytes, omit_images)?
            };
            row.validated_bytes = std::num::NonZeroU64::new(bytes - before);
        }
        Ok(Prepared {
            totals: (entries, bytes),
            transaction,
            claims,
            images,
        })
    }

    fn stage_writes(
        &self,
        writes: Vec<Write<HistoryEvent>>,
        through: u32,
        origin: &Origin<'_>,
    ) -> Result<(Transaction<HistoryEvent>, Option<Claims>), WireFault> {
        if matches!(origin, Origin::Application | Origin::Restored(_)) {
            let claims = super::standalone::check(self, &writes, through)?;
            return self
                .entries
                .stage(writes, projects)
                .map(|staged| (staged, Some(claims)))
                .map_err(super::standalone::projection_error);
        }
        self.entries
            .stage(writes, projects)
            .map(|staged| (staged, None))
            .map_err(surface_fault)
    }

    fn admit_reserved_size(&self, row: &Row<HistoryEvent>, bytes: u64, size: u64) -> Result<u64, WireFault> {
        if !matches!(
            (&row.event, &row.surface_op),
            (
                HistoryEvent::User { .. },
                super::super::history_surface::Operation::Append(_)
            )
        ) {
            return Err(WireFault::Run(Fault::InvalidHistorySnapshot));
        }
        self.admit_size(bytes, size)
    }

    fn admit_row_size(&self, row: &mut Row<HistoryEvent>, bytes: u64, omit_images: bool) -> Result<u64, WireFault> {
        let seq = u64::from(row.seq.value());
        let fit = |event: &HistoryEvent| {
            let size = self.entry_size(event, seq, (&row.surface_op, &row.order))?;
            let total = bytes.saturating_add(size);
            if total > self.limits.bytes {
                return Err(WireFault::Run(Fault::HistoryBytes {
                    limit: self.limits.bytes,
                }));
            }
            Ok(total)
        };
        match fit(&row.event) {
            Err(WireFault::Run(Fault::HistoryEntryBytes { .. } | Fault::HistoryBytes { .. }))
                if omit_images && super::generated_images::omit(&mut row.event) =>
            {
                fit(&row.event)
            }
            result => result,
        }
    }

    pub(in crate::run_engine) fn commit(&mut self, staged: Vec<Pending>) -> Result<u32, Fault> {
        if self.caller.is_some() || self.drops_images() {
            return self
                .append(staged.into_iter().map(|row| row.event).collect())
                .map_err(|error| match error {
                    WireFault::Run(fault) => fault,
                    WireFault::Input(_) | WireFault::Output(_) => Fault::InvalidHistorySnapshot,
                });
        }
        let totals = self.check(staged.iter().map(|item| item.bytes))?;
        let (writes, widths): (Vec<_>, Vec<_>) = staged
            .into_iter()
            .map(|item| {
                (
                    Write {
                        event: item.event,
                        surface_op: Default::default(),
                    },
                    item.bytes,
                )
            })
            .unzip();
        let mut transaction = self
            .entries
            .stage(writes, projects)
            .map_err(|_| Fault::InvalidHistorySnapshot)?;
        for (row, width) in transaction.rows_mut().iter_mut().zip(widths) {
            row.validated_bytes = std::num::NonZeroU64::new(width);
        }
        self.commit_transaction(totals, transaction, None)?;
        Ok(totals.0)
    }

    fn commit_transaction(
        &mut self,
        totals: (u32, u64),
        transaction: Transaction<HistoryEvent>,
        claims: Option<Claims>,
    ) -> Result<(), Fault> {
        let claimed = match claims {
            Some(staged) => staged,
            None => self
                .identifiers
                .scan(transaction.rows().iter().map(|row| &row.event))
                .map_err(|message| Fault::InvalidHistoryContent { message })?,
        };
        self.commit_tallies(totals, transaction.rows())?;
        self.entries
            .commit(transaction)
            .map_err(|_| Fault::InvalidHistorySnapshot)?;
        self.identifiers.commit(claimed);
        Ok(())
    }

    pub(in crate::run_engine) fn pending_sequence(
        &self,
        offset: usize,
    ) -> Result<super::super::history_surface::Sequence, WireFault> {
        let position = self
            .entries
            .rows()
            .len()
            .checked_add(offset)
            .and_then(|n| n.checked_add(1))
            .and_then(|seq| u32::try_from(seq).ok())
            .ok_or(WireFault::Run(Fault::InvalidHistorySnapshot))?;
        super::super::history_surface::Sequence::checked(position).map_err(surface_fault)
    }

    pub(in crate::run_engine) fn event_at(
        &self,
        sequence: super::super::history_surface::Sequence,
    ) -> Option<&HistoryEvent> {
        let index = usize::try_from(sequence.value().checked_sub(1)?).ok()?;
        self.entries.rows().get(index).map(|row| &row.event)
    }

    pub(in crate::run_engine) fn messages(&self) -> impl DoubleEndedIterator<Item = &Arc<Message>> {
        self.surface().map(|entry| entry.message)
    }

    pub(in crate::run_engine) fn surface(&self) -> impl DoubleEndedIterator<Item = EntryView<'_>> {
        self.entries
            .visible()
            .filter_map(|row| row.event.message().map(|message| EntryView { seq: row.seq, message }))
    }

    /// The ids of the calls of this history, if its messages do not show all of them.
    pub(in crate::run_engine) fn hidden_calls(&self) -> std::collections::HashSet<String> {
        if self.generation() == 0 {
            return Default::default();
        }
        self.identifiers.calls().cloned().collect()
    }

    pub(in crate::run_engine) fn generation(&self) -> u32 {
        self.entries.generation()
    }
}

fn surface_fault(_fault: super::super::history_surface::Fault) -> WireFault {
    WireFault::Run(Fault::InvalidHistorySnapshot)
}

fn projects(event: &HistoryEvent) -> bool {
    event.message().is_some()
}

impl HistoryEvent {
    pub(in crate::run_engine) fn message(&self) -> Option<&Arc<Message>> {
        match self {
            Self::Assistant { message, .. } => Some(message),
            Self::User { message } | Self::ToolResult { message, .. } => Some(message),
            Self::ToolCall { .. }
            | Self::CompactionStart { .. }
            | Self::CompactionPrune { .. }
            | Self::CompactionSummary(_)
            | Self::CompactionEnd(_) => None,
        }
    }
}
