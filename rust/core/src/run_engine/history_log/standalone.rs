//! An application journal uses the same staging, indexing and projection as a running conversation.
mod messages;
use super::{Checkpoint, HistoryEntry, HistoryEvent, HistoryLog, HistorySurfaceNode, Write};
use crate::{
    history::{replacement::Violation, storage::HistoryLimits},
    model::Message,
    run_engine::{
        WireFault,
        agent::Error,
        history_surface::{Operation, Replace, Replacement, Sequence},
        retention::{ImageRetention, ImageRetentionSnapshot},
    },
};
use std::{ops::RangeInclusive, sync::Arc};

/// An event and its operation on the visible projection. Appending is the default.
pub struct HistoryWrite(Write<HistoryEvent>);

impl HistoryEntry {
    /// Read the recorded event, including optional counters. Message and tool payloads remain shared.
    pub fn event(&self) -> HistoryEvent<u64, crate::run_engine::agent::Usage> {
        self.event
            .clone()
            .convert(|n| crate::composition::observation_counter(n, 0.), |raw| (&raw).into())
    }
}

impl HistoryWrite {
    /// Add a user text message with a distinct, non-empty ID.
    pub fn user(id: impl Into<String>, text: impl Into<String>) -> Self {
        Self(Write {
            event: HistoryEvent::User {
                message: Arc::new(Message::user_text(id, text)),
            },
            surface_op: Operation::default(),
        })
    }

    /// Copy an existing event and its projection operation, retaining shared messages.
    pub fn from_entry(entry: &HistoryEntry) -> Self {
        Self(Write {
            event: entry.event.clone(),
            surface_op: entry.surface_op.clone(),
        })
    }

    /// Replace the visible messages inside an inclusive range. The original entries are preserved.
    pub fn replace(mut self, range: RangeInclusive<u32>) -> Result<Self, Error> {
        let (from, to) = range.into_inner();
        let valid = |n| Sequence::checked(n).map_err(|_| Error::config(Violation::Span.message()));
        self.0.surface_op = Operation::Replace(Replacement {
            from: valid(from)?,
            to: valid(to)?,
            op: Replace::Replace,
            targets: None,
        });
        Ok(self)
    }

    /// Select exact visible positions. The new message replaces the first selected position.
    pub fn replace_targets(mut self, targets: impl IntoIterator<Item = u32>) -> Result<Self, Error> {
        let positions = targets
            .into_iter()
            .map(Sequence::checked)
            .collect::<Result<_, _>>()
            .map_err(|_| Error::config(Violation::Targets.message()))?;
        let selection = Replacement::explicit(positions).map_err(|_| Error::config(Violation::Targets.message()))?;
        self.0.surface_op = Operation::Replace(selection);
        Ok(self)
    }
}

/// An append-only conversation. Hidden entries count toward capacity and remain in snapshots.
pub struct History(pub(in crate::run_engine) HistoryLog);

impl History {
    /// Open an empty journal. The default limits admit 100,000 entries, 16 MiB each and 128 MiB total.
    pub fn new(limits: HistoryLimits) -> Result<Self, Error> {
        let resolved = limits.resolve().map_err(|e| Error::config(e.message))?;
        Ok(Self(HistoryLog::empty(resolved)))
    }

    /// Rebuild indexes and visible messages. Image retention is disabled until configured.
    pub fn from_snapshot(snapshot: Checkpoint, limits: HistoryLimits) -> Result<Self, Error> {
        let mut history = Self::new(limits)?;
        snapshot.check_length(history.0.limits.entries)?;
        history.0.restore_application(snapshot).map_err(restoring)?;
        Ok(history)
    }

    /// Append one event and return its durable sequence number.
    pub fn append(&mut self, write: HistoryWrite) -> Result<u32, Error> {
        let added = self.append_batch([write])?;
        added
            .first()
            .map(|row| row.seq.value())
            .ok_or_else(|| Error::host("missing committed history entry"))
    }

    /// Commit all writes together. A failure leaves the journal, counters and projection unchanged.
    pub fn append_batch(&mut self, writes: impl IntoIterator<Item = HistoryWrite>) -> Result<&[HistoryEntry], Error> {
        let rows = writes.into_iter().map(|write| write.0).collect();
        Ok(self
            .0
            .append_rows(rows, (false, None), super::transactions::Origin::Application)?)
    }

    /// All entries, including those hidden by later replacements.
    pub fn entries(&self) -> impl DoubleEndedIterator<Item = &HistoryEntry> {
        self.0.views()
    }

    /// All rows up to the last completed message or tool group.
    pub fn completed_prefix(&self) -> &[HistoryEntry] {
        self.0.completed_prefix().unwrap_or_default()
    }

    /// Project messages with their original sequence numbers in model order.
    pub fn surface(&self) -> impl DoubleEndedIterator<Item = HistorySurfaceNode<'_>> {
        self.0.surface()
    }

    /// Project visible messages in model order.
    pub fn messages(&self) -> impl DoubleEndedIterator<Item = &Arc<Message>> {
        self.0.messages()
    }

    /// Count of successful replacements. Initially zero.
    pub fn generation(&self) -> u32 {
        self.0.generation()
    }

    /// Save all rows and their operations. The snapshot shares immutable message data.
    pub fn snapshot(&self) -> Result<Checkpoint, Error> {
        Ok(self.0.owned_checkpoint(&Default::default())?)
    }

    /// Apply a retention window to the journal. Without one, the journal keeps all images.
    pub fn configure_image_retention(&mut self, retention: ImageRetention) -> Result<(), Error> {
        retention.validate().map_err(Error::config)?;
        Ok(self.0.configure_images(Some(retention.policy()))?)
    }

    /// Summary since opening, absent for an unconfigured journal.
    pub fn image_retention_stats(&self) -> Result<Option<ImageRetentionSnapshot>, Error> {
        Ok(self.0.image_stats()?)
    }
}

fn restoring(fault: WireFault) -> Error {
    use crate::{history::storage::snapshot_prefix, run_engine::Fault};
    let (entry, limit) = match fault {
        WireFault::Run(Fault::HistoryEntryBytes { limit }) => (true, limit),
        WireFault::Run(Fault::HistoryBytes { limit }) => (false, limit),
        other => return other.into(),
    };
    Error::limit("HISTORY_LIMIT", format!("{}{limit}-byte limit", snapshot_prefix(entry)))
}

fn refusal(reason: Violation) -> WireFault {
    WireFault::Run(crate::run_engine::Fault::InvalidHistoryContent {
        message: reason.message().into(),
    })
}

pub(super) fn projection_error(fault: crate::run_engine::history_surface::Fault) -> WireFault {
    use crate::run_engine::history_surface::Fault;
    match fault {
        Fault::NoTargets | Fault::UnknownTarget(_) => refusal(Violation::Invisible),
        Fault::DuplicateTarget(_) => refusal(Violation::Targets),
        Fault::InvalidSequence => WireFault::Run(crate::run_engine::Fault::InvalidHistorySnapshot),
    }
}

pub(super) fn check(writes: &[Write<HistoryEvent>], through: u32) -> Result<(), WireFault> {
    let count = u32::try_from(writes.len()).map_err(|_| WireFault::Run(crate::run_engine::Fault::IdExhausted))?;
    let start = through
        .checked_sub(count)
        .ok_or(WireFault::Run(crate::run_engine::Fault::InvalidHistorySnapshot))?;
    for (write, position) in writes.iter().zip(start..through) {
        if let Some(message) = write.event.message() {
            let path = format!("history entry {} {}.message", position + 1, write.event.kind());
            crate::history::content::validate_stored(message, &path, &mut |_, _| Ok(()))
                .map_err(|e| WireFault::Run(crate::run_engine::Fault::InvalidHistoryContent { message: e.message }))?;
        }
        if let Operation::Replace(op) = &write.surface_op {
            validate(op, f64::from(position) + 1., write.event.message().is_some()).map_err(refusal)?;
        }
    }
    Ok(())
}

fn validate(op: &Replacement, next: f64, message: bool) -> Result<(), Violation> {
    use crate::history::replacement::{carries_message, contains, span, target};
    let from = f64::from(op.from.value());
    let to = f64::from(op.to.value());
    let lower = || Ok::<_, Violation>(from);
    let upper = || Ok(to);
    if !span(next, lower, upper)? {
        return Err(Violation::Span);
    }
    if let Some(targets) = &op.targets {
        let mut seen = std::collections::BTreeSet::new();
        if targets.is_empty()
            || targets
                .iter()
                .any(|n| !seen.insert(n) || !target(f64::from(n.value()), next))
        {
            return Err(Violation::Targets);
        }
        for n in targets {
            if !contains(f64::from(n.value()), lower, upper)? {
                return Err(Violation::Outside);
            }
        }
    }
    carries_message(message)
}
