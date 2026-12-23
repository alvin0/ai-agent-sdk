//! Stage pruning with the history transaction. Only retained image rows are indexed.
use super::{Fault, HistoryEvent, HistoryLog, Row, WireFault};
use crate::{
    model::Message,
    run_engine::request_images::{Counts, image_count, images, project_blocks, project_images},
};
use std::collections::VecDeque;

type Position = (usize, usize);

pub(super) struct Persisted {
    latest: u32,
    retained: usize,
    rows: VecDeque<Position>,
    counts: Counts,
}

#[derive(Default)]
pub(super) struct Changes {
    replaced: Vec<(usize, HistoryEvent, u64)>,
    added: VecDeque<Position>,
    counts: Counts,
    retained: usize,
    partial: Option<Position>,
}

fn prune(event: &mut HistoryEvent, keep: usize, totals: &mut Counts) -> Result<(), WireFault> {
    let mut limit = u32::try_from(keep).map_err(|_| WireFault::Run(Fault::InvalidConfig))?;
    if let HistoryEvent::ToolResult { result, .. } = event {
        let extra = result.additional_context.iter().map(images).sum::<usize>();
        let blocks = &mut std::sync::Arc::make_mut(result).additional_context;
        let counts = project_blocks(blocks.iter_mut().rev(), limit).map_err(WireFault::Run)?;
        totals.images = totals.images.saturating_add(counts.images);
        totals.saved = totals.saved.saturating_add(counts.saved);
        limit = limit.saturating_sub(u32::try_from(extra).map_err(|_| WireFault::Run(Fault::InvalidConfig))?);
    }
    let message = match event {
        HistoryEvent::Assistant { message, .. }
        | HistoryEvent::User { message }
        | HistoryEvent::ToolResult { message, .. } => message,
        _ => return Err(WireFault::Run(Fault::InvalidHistorySnapshot)),
    };
    let counts = project_images(std::slice::from_mut(message), limit).map_err(WireFault::Run)?;
    if let HistoryEvent::ToolResult { result, .. } = event {
        // The result mirrors the model message. Count the image once and both copies' bytes.
        let copies = result.content.iter().map(images).sum::<usize>();
        let kept =
            u32::try_from(copies.saturating_sub(counts.images)).map_err(|_| WireFault::Run(Fault::InvalidConfig))?;
        let blocks = &mut std::sync::Arc::make_mut(result).content;
        let duplicate = project_blocks(blocks.iter_mut().rev(), kept).map_err(WireFault::Run)?;
        totals.saved = totals.saved.saturating_add(duplicate.saved);
    }
    totals.images = totals.images.saturating_add(counts.images);
    totals.saved = totals.saved.saturating_add(counts.saved);
    Ok(())
}

impl HistoryLog {
    pub(in crate::run_engine) fn persist_images(&mut self, latest: u32) -> Result<(), WireFault> {
        if f64::from(latest) > crate::history::image_constants::MAX_IMAGE_RETENTION_KEEP_LATEST {
            return Err(WireFault::Run(Fault::InvalidConfig));
        }
        self.retention = Some(Box::new(Persisted {
            latest,
            retained: 0,
            rows: VecDeque::new(),
            counts: Counts::default(),
        }));
        Ok(())
    }

    pub(in crate::run_engine) fn persisted_images(&self) -> (&'static str, usize, usize) {
        self.retention.as_ref().map_or(("keep", 0, 0), |state| {
            ("drop-pruned", state.counts.images, state.counts.saved)
        })
    }

    pub(in crate::run_engine) fn prune_projection(
        &self,
        messages: &mut [std::sync::Arc<Message>],
    ) -> Result<(), Fault> {
        if let Some(state) = self.retention.as_ref() {
            project_images(messages, state.latest)?;
        }
        Ok(())
    }

    pub(super) fn stage_images(
        &self,
        rows: &mut [Row<HistoryEvent>],
        bytes: &mut u64,
    ) -> Result<Option<Changes>, WireFault> {
        let Some(state) = self.retention.as_ref() else {
            return Ok(None);
        };
        let base = self.entries.rows().len();
        let mut changes = Changes::default();
        let limit = usize::try_from(state.latest).map_err(|_| WireFault::Run(Fault::InvalidConfig))?;
        let mut available = limit;
        for (index, row) in rows.iter_mut().enumerate().rev() {
            let count = image_count(&row.event);
            if count == 0 {
                continue;
            }
            let keep = count.min(available);
            if keep < count {
                row.order = None;
                prune(&mut row.event, keep, &mut changes.counts)?;
            }
            if keep > 0 {
                changes.added.push_front((base + index, keep));
            }
            available -= keep;
        }
        if changes.added.is_empty() && changes.counts.images == 0 {
            return Ok(None);
        }
        changes.retained = limit - available + state.retained.min(available);
        let mut excess = state.retained.saturating_sub(available);
        for &(index, count) in &state.rows {
            if excess == 0 {
                break;
            }
            let row = self
                .entries
                .rows()
                .get(index)
                .ok_or(WireFault::Run(Fault::InvalidHistorySnapshot))?;
            let keep = count.saturating_sub(excess);
            let mut projected = row.event.clone();
            prune(&mut projected, keep, &mut changes.counts)?;
            let size = |event| self.entry_size(event, u64::from(row.seq.value()), &row.surface_op);
            let previous = if let Some(width) = row.validated_bytes {
                width.get()
            } else {
                size(&row.event)?
            };
            *bytes = bytes
                .checked_sub(previous)
                .ok_or(WireFault::Run(Fault::InvalidHistorySnapshot))?;
            let width = size(&projected)?;
            *bytes = bytes.saturating_add(width);
            changes.replaced.push((index, projected, width));
            if keep > 0 {
                changes.partial = Some((index, keep));
            }
            excess = excess.saturating_sub(count);
        }
        Ok(Some(changes))
    }

    pub(super) fn publish_images(&mut self, changes: Changes) {
        let Some(state) = self.retention.as_mut() else { return };
        for (index, event, width) in changes.replaced {
            state.rows.pop_front();
            if let Some(previous) = self.entries.row_mut(index) {
                previous.order = None;
                previous.event = event;
                previous.validated_bytes = std::num::NonZeroU64::new(width);
            }
        }
        if let Some(row) = changes.partial {
            state.rows.push_front(row);
        }
        state.rows.extend(changes.added);
        state.retained = changes.retained;
        state.counts.images = state.counts.images.saturating_add(changes.counts.images);
        state.counts.saved = state.counts.saved.saturating_add(changes.counts.saved);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn input(id: u32) -> Result<HistoryEvent, serde_json::Error> {
        let image = json!({"type":"image","source":{"kind":"base64","data":"Z".repeat(2048)}});
        let message = serde_json::from_value(json!({
            "role":"user","source":{"kind":"user"},"id":id.to_string(),
            "content":[image,{"type":"tool-result","content":[image]}]
        }))?;
        Ok(HistoryEvent::User { message })
    }

    #[test]
    fn retained_suffix_is_independent_of_batching() -> Result<(), Box<dyn std::error::Error>> {
        for keep in 0..=9 {
            let mut one = HistoryLog::new(Default::default())?;
            let mut many = HistoryLog::new(Default::default())?;
            one.persist_images(keep)?;
            many.persist_images(keep)?;
            one.append((1..=4).map(input).collect::<Result<_, _>>()?)?;
            for id in 1..=4 {
                many.append(vec![input(id)?])?;
            }
            assert_eq!(one.persisted_images(), many.persisted_images());
            assert_eq!(one.persisted_images().1, 8_usize.saturating_sub(usize::try_from(keep)?));
            assert_eq!(one.bytes, many.bytes);
            assert_eq!(
                serde_json::to_value(one.snapshot())?,
                serde_json::to_value(many.snapshot())?
            );
            let before = serde_json::to_value(many.snapshot())?;
            assert!(many.append(vec![input(1)?]).is_err());
            assert_eq!(before, serde_json::to_value(many.snapshot())?);
            assert_eq!(one.persisted_images(), many.persisted_images());
        }
        Ok(())
    }
}
