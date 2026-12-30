//! Maintain the visible history index transactionally across replacement writes.
use super::super::history_surface::{Fault, Operation, Sequence, Surface};
use super::order::Order;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine) struct Write<T> {
    pub(in crate::run_engine) event: T,
    #[serde(default, skip_serializing_if = "append")]
    pub(in crate::run_engine) surface_op: Operation,
}

fn append(operation: &Operation) -> bool {
    matches!(operation, Operation::Append(_))
}

/// A committed entry. Replacements change visibility without changing earlier rows.
pub struct Row<T> {
    /// One-based position in the original log.
    pub seq: Sequence,
    pub(in crate::run_engine) event: T,
    /// Projection change, normally an append.
    pub surface_op: Operation,
    projects: bool,
    // Typed deserialization moves flattened fields behind required fields.
    pub(super) order: Order,
    // Only committed Rust-owned rows have a reusable width. Never read it from a snapshot.
    pub(super) validated_bytes: Option<std::num::NonZeroU64>,
}

impl Row<super::HistoryEvent> {
    /// Journal event tag, such as user, assistant or tool-result.
    pub fn kind(&self) -> &'static str {
        self.event.kind()
    }

    /// The recorded message, including one hidden by a later replacement.
    pub fn message(&self) -> Option<&crate::model::Message> {
        self.event.message().map(std::sync::Arc::as_ref)
    }
}

impl Serialize for Row<super::HistoryEvent> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Body<'a, T> {
            seq: Sequence,
            event: &'a T,
            surface_op: &'a Operation,
        }
        let body = Body {
            seq: self.seq,
            event: &self.event,
            surface_op: &self.surface_op,
        };
        if let Some(order) = &self.order {
            return order.write(self, serializer);
        }
        body.serialize(serializer)
    }
}

pub(in crate::run_engine) struct SurfaceStore<T> {
    rows: Vec<Row<T>>,
    visible: Surface,
    generation: u32,
}

impl<T> Default for SurfaceStore<T> {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            visible: Surface::default(),
            generation: 0,
        }
    }
}

pub(in crate::run_engine) struct Transaction<T> {
    base: usize,
    rows: Vec<Row<T>>,
    visibility: Option<Surface>,
    generation: u32,
}

impl<T> SurfaceStore<T> {
    pub(in crate::run_engine) fn stage(
        &self,
        writes: Vec<Write<T>>,
        projects: impl Fn(&T) -> bool,
    ) -> Result<Transaction<T>, Fault> {
        let rows = self.stage_rows(writes, projects)?;
        let replacements = rows
            .iter()
            .filter(|row| matches!(row.surface_op, Operation::Replace(_)))
            .count();
        let generation = self
            .generation
            .checked_add(u32::try_from(replacements).map_err(|_| Fault::InvalidSequence)?)
            .ok_or(Fault::InvalidSequence)?;
        let visibility = (replacements > 0).then(|| self.replacements(&rows)).transpose()?;
        Ok(Transaction {
            base: self.rows.len(),
            rows,
            visibility,
            generation,
        })
    }

    fn stage_rows(&self, writes: Vec<Write<T>>, projects: impl Fn(&T) -> bool) -> Result<Vec<Row<T>>, Fault> {
        let first = self.rows.len().checked_add(1).ok_or(Fault::InvalidSequence)?;
        writes
            .into_iter()
            .enumerate()
            .map(|(position, write)| {
                let index = first.checked_add(position).ok_or(Fault::InvalidSequence)?;
                let seq = Sequence::checked(u32::try_from(index).map_err(|_| Fault::InvalidSequence)?)?;
                let projects = projects(&write.event);
                Ok(Row {
                    seq,
                    event: write.event,
                    surface_op: write.surface_op,
                    projects,
                    order: None,
                    validated_bytes: None,
                })
            })
            .collect()
    }

    fn replacements(&self, rows: &[Row<T>]) -> Result<Surface, Fault> {
        let mut staged = self.visible.clone();
        for row in rows {
            if row.projects {
                staged.apply(row.seq, &row.surface_op)?;
            } else if matches!(row.surface_op, Operation::Replace(_)) {
                return Err(Fault::InvalidSequence);
            }
        }
        Ok(staged)
    }

    pub(in crate::run_engine) fn commit(&mut self, transaction: Transaction<T>) -> Result<(), Fault> {
        let Transaction {
            base,
            rows,
            visibility,
            generation,
        } = transaction;
        if self.rows.len() != base {
            return Err(Fault::InvalidSequence);
        }
        if let Some(visibility) = visibility {
            self.visible = visibility;
        } else {
            for row in rows.iter().filter(|row| row.projects) {
                self.visible.apply(row.seq, &row.surface_op)?;
            }
        }
        self.rows.extend(rows);
        self.generation = generation;
        Ok(())
    }

    pub(super) fn set_orders(&mut self, orders: Vec<Order>) {
        for (row, order) in self.rows.iter_mut().zip(orders) {
            row.order = order;
        }
    }

    pub(super) fn row_mut(&mut self, index: usize) -> Option<&mut Row<T>> {
        self.rows.get_mut(index)
    }

    pub(in crate::run_engine) fn rows(&self) -> &[Row<T>] {
        &self.rows
    }

    pub(in crate::run_engine) const fn generation(&self) -> u32 {
        self.generation
    }

    pub(in crate::run_engine) fn visible(&self) -> impl DoubleEndedIterator<Item = &Row<T>> {
        self.visible.sequences().filter_map(|seq| {
            let position = usize::try_from(seq.value().checked_sub(1)?).ok()?;
            self.rows.get(position)
        })
    }
}

impl<T> Transaction<T> {
    pub(in crate::run_engine) fn rows(&self) -> &[Row<T>] {
        &self.rows
    }

    pub(super) fn rows_mut(&mut self) -> &mut [Row<T>] {
        &mut self.rows
    }
}
