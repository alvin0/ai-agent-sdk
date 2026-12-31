//! Stage pruning with the history transaction. Only retained image rows are indexed.
use super::{Fault, HistoryEvent, HistoryLog, Row, WireFault};
use crate::run_engine::retention::{ImagePersistence, ImageRetentionSnapshot};
use crate::{
    model::Message,
    run_engine::{
        image_text::Placeholder,
        request_images::{Counts, Requests, Window, image_count, project_images, prune_blocks},
        wire::encode,
    },
};
use serde::Deserialize;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

type Position = (usize, usize);

/// The retention that an application configures for a journal, with the counts
/// that it had before.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine) struct Images {
    pub(in crate::run_engine) keep_latest: u32,
    #[serde(default)]
    pub(in crate::run_engine) drop_pruned: bool,
    #[serde(default)]
    pub(in crate::run_engine) placeholder: Placeholder,
    #[serde(default)]
    pub(in crate::run_engine) requested: Counts,
    #[serde(default)]
    pub(in crate::run_engine) persisted: Counts,
}

impl Images {
    fn window(&self) -> Result<Window, WireFault> {
        Window::new(self.keep_latest, self.placeholder.clone()).map_err(WireFault::Run)
    }
}

pub(super) struct Policy {
    window: Window,
    /// Drop older images from the journal itself, not only from requests.
    drops: bool,
    retained: usize,
    rows: VecDeque<Position>,
    counts: Counts,
    requested: Arc<Mutex<Counts>>,
    /// Rows that lost an image after a reader could see them, in order.
    changed: Vec<usize>,
}

#[derive(Default)]
pub(super) struct Changes {
    replaced: Vec<(usize, HistoryEvent, u64)>,
    added: VecDeque<Position>,
    counts: Counts,
    retained: usize,
    partial: Option<Position>,
}

fn prune(event: &mut HistoryEvent, excess: usize, window: &Window) -> Result<Counts, WireFault> {
    let (message, result) = match event {
        HistoryEvent::Assistant { message, .. } | HistoryEvent::User { message } => (message, None),
        HistoryEvent::ToolResult { message, result, .. } => (message, Some(result)),
        _ => return Err(WireFault::Run(Fault::InvalidHistorySnapshot)),
    };
    let texts = window.placeholder.of(message).map_err(WireFault::Run)?;
    let cut = |blocks: &mut [crate::model::ContentBlock], excess, before| {
        prune_blocks(blocks, excess, (&texts, before)).map_err(WireFault::Run)
    };
    let mut totals = cut(&mut Arc::make_mut(message).content, excess, 0)?;
    if let Some(result) = result {
        // The result mirrors the model message. Count the image once and both copies' bytes.
        let result = Arc::make_mut(result);
        let mirrored = cut(&mut result.content, totals.images, 0)?;
        totals.add(Counts {
            images: 0,
            saved: mirrored.saved,
        });
        let rest = excess.saturating_sub(totals.images);
        totals.add(cut(&mut result.additional_context, rest, totals.images)?);
    }
    texts.follow(message, totals.images).map_err(WireFault::Run)?;
    Ok(totals)
}

impl HistoryLog {
    pub(super) fn image_policy(&self) -> Option<crate::run_engine::retention::ImageRetention> {
        let policy = self.retention.as_ref()?;
        Some(crate::run_engine::retention::ImageRetention::current(
            policy.window.latest,
            policy.drops,
            &policy.window.placeholder,
        ))
    }

    /// Set the retention of this journal. Rows that it already holds are
    /// pruned once. Its counts continue.
    pub(in crate::run_engine) fn configure_images(&mut self, images: Option<Images>) -> Result<(), WireFault> {
        let Some(images) = images else {
            self.retention = None;
            return Ok(());
        };
        let window = images.window()?;
        let limit = usize::try_from(window.latest).map_err(|_| WireFault::Run(Fault::InvalidConfig))?;
        let mut state = Policy {
            window,
            drops: images.drop_pruned,
            retained: 0,
            rows: VecDeque::new(),
            counts: images.persisted,
            requested: Arc::new(Mutex::new(images.requested)),
            changed: Vec::new(),
        };
        if let Some(previous) = self.retention.take() {
            state.counts = previous.counts;
            state.requested = previous.requested;
            state.changed = previous.changed;
        }
        if state.drops {
            let held = self.entries.rows().iter().map(|row| image_count(&row.event));
            state.rows = held.enumerate().filter(|(_, count)| *count > 0).collect();
            state.retained = state.rows.iter().map(|(_, count)| count).sum();
        }
        let excess = crate::image_retention::excess(state.retained, limit);
        let mut changes = Changes {
            retained: state.retained - excess,
            ..Changes::default()
        };
        let mut bytes = self.bytes;
        self.prune_stored(&state, (&mut changes, &mut bytes), excess)?;
        self.retention = Some(Box::new(state));
        self.publish_images(changes);
        self.bytes = bytes;
        Ok(())
    }

    pub(in crate::run_engine) fn drops_images(&self) -> bool {
        self.retention.as_ref().is_some_and(|state| state.drops)
    }

    /// The projection of a run's requests. The run's own limit comes from its session.
    pub(in crate::run_engine) fn image_requests(&self, limit: Option<&Images>) -> Result<Requests, WireFault> {
        let state = self.retention.as_ref();
        let totals = || state.map_or_else(Arc::default, |state| Arc::clone(&state.requested));
        Ok(Requests {
            stored: state.filter(|state| state.drops).map(|state| state.window.clone()),
            limit: limit.map(|images| Ok((images.window()?, totals()))).transpose()?,
        })
    }

    pub(in crate::run_engine) fn record_images(&self, counts: Counts) -> Result<(), WireFault> {
        if let Some(state) = &self.retention {
            let mut totals = state
                .requested
                .lock()
                .map_err(|_| WireFault::Run(Fault::CompletionOrder))?;
            totals.add(counts);
        }
        Ok(())
    }

    /// What the public History reports. A journal without a policy has nothing.
    pub(in crate::run_engine) fn image_report(&self) -> Result<String, WireFault> {
        encode(&self.image_stats()?)
    }

    pub(in crate::run_engine) fn image_stats(&self) -> Result<Option<ImageRetentionSnapshot>, WireFault> {
        let Some(state) = &self.retention else {
            return Ok(None);
        };
        let rows = self.entries.rows().iter();
        let retained = rows.map(|row| image_count(&row.event)).sum::<usize>();
        let requested = *state
            .requested
            .lock()
            .map_err(|_| WireFault::Run(Fault::CompletionOrder))?;
        Ok(Some(ImageRetentionSnapshot {
            keep_latest: state.window.latest,
            persist: if state.drops {
                ImagePersistence::DropPruned
            } else {
                ImagePersistence::Keep
            },
            images_retained: retained,
            images_pruned: requested.images,
            bytes_saved: requested.saved,
            request_images_pruned: requested.images,
            request_bytes_saved: requested.saved,
            persisted_images_pruned: state.counts.images,
            persisted_bytes_saved: state.counts.saved,
        }))
    }

    /// The rows that changed since a reader saw `seen` of the changes.
    pub(in crate::run_engine) fn changed_rows(&self, seen: usize) -> (usize, Vec<&Row<HistoryEvent>>) {
        let changed = self.retention.as_ref().map_or(&[][..], |state| &state.changed);
        let rows = self.entries.rows();
        let fresh = changed.get(seen..).unwrap_or_default().iter();
        (changed.len(), fresh.filter_map(|index| rows.get(*index)).collect())
    }

    pub(in crate::run_engine) fn persisted_images(&self) -> usize {
        self.retention.as_ref().map_or(0, |state| state.counts.images)
    }

    pub(in crate::run_engine) fn prune_projection(&self, messages: &mut [Arc<Message>]) -> Result<(), Fault> {
        if let Some(state) = self.retention.as_ref().filter(|state| state.drops) {
            project_images(messages, &state.window)?;
        }
        Ok(())
    }

    /// Give messages the images that a request of this journal has.
    pub(in crate::run_engine) fn show_requested_images(&self, messages: &mut [Arc<Message>]) -> Result<(), Fault> {
        if let Some(state) = &self.retention {
            project_images(messages, &state.window)?;
        }
        Ok(())
    }

    pub(super) fn stage_images(
        &self,
        rows: &mut [Row<HistoryEvent>],
        bytes: &mut u64,
    ) -> Result<Option<Changes>, WireFault> {
        let Some(state) = self.retention.as_ref().filter(|state| state.drops) else {
            return Ok(None);
        };
        let base = self.entries.rows().len();
        let mut changes = Changes::default();
        let limit = usize::try_from(state.window.latest).map_err(|_| WireFault::Run(Fault::InvalidConfig))?;
        let added = rows.iter().map(|row| image_count(&row.event)).sum::<usize>();
        if added == 0 {
            return Ok(None);
        }
        let overflow = crate::image_retention::excess(state.retained.saturating_add(added), limit);
        let [stored, mut excess] = crate::image_retention::allocate(state.retained, overflow);
        self.prune_stored(state, (&mut changes, bytes), stored)?;
        changes.retained = state.retained + added - overflow;
        for (index, row) in rows.iter_mut().enumerate() {
            let count = image_count(&row.event);
            let gone = count.min(excess);
            if gone > 0 {
                super::order::pruned(&mut row.order);
                changes.counts.add(prune(&mut row.event, gone, &state.window)?);
                excess -= gone;
            }
            if count > gone {
                changes.added.push_back((base + index, count - gone));
            }
        }
        Ok(Some(changes))
    }

    /// Prune the oldest images of the rows that the journal already holds.
    fn prune_stored(
        &self,
        state: &Policy,
        (changes, bytes): (&mut Changes, &mut u64),
        mut excess: usize,
    ) -> Result<(), WireFault> {
        for &(index, count) in &state.rows {
            if excess == 0 {
                break;
            }
            let row = self
                .entries
                .rows()
                .get(index)
                .ok_or(WireFault::Run(Fault::InvalidHistorySnapshot))?;
            let gone = count.min(excess);
            let mut projected = row.event.clone();
            changes.counts.add(prune(&mut projected, gone, &state.window)?);
            let size = |event| self.entry_size(event, u64::from(row.seq.value()), (&row.surface_op, &row.order));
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
            if count > gone {
                changes.partial = Some((index, count - gone));
            }
            excess -= gone;
        }
        Ok(())
    }

    pub(super) fn publish_images(&mut self, changes: Changes) {
        let Some(state) = self.retention.as_mut() else { return };
        for (index, event, width) in changes.replaced {
            state.rows.pop_front();
            state.changed.push(index);
            if let Some(previous) = self.entries.row_mut(index) {
                super::order::pruned(&mut previous.order);
                previous.event = event;
                previous.validated_bytes = std::num::NonZeroU64::new(width);
            }
        }
        if let Some(row) = changes.partial {
            state.rows.push_front(row);
        }
        state.rows.extend(changes.added);
        state.retained = changes.retained;
        state.counts.add(changes.counts);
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

    fn dropping(keep: u32) -> Result<Option<Images>, serde_json::Error> {
        serde_json::from_value(json!({"keepLatest":keep,"dropPruned":true})).map(Some)
    }

    #[test]
    fn a_policy_that_comes_later_prunes_the_same_rows() -> Result<(), Box<dyn std::error::Error>> {
        let rows = || (1..=4).map(input).collect::<Result<Vec<_>, _>>();
        let mut before = HistoryLog::new(Default::default())?;
        before.configure_images(dropping(3)?)?;
        before.append(rows()?)?;
        let mut after = HistoryLog::new(Default::default())?;
        after.append(rows()?)?;
        assert_eq!(after.image_report()?, "null");
        after.configure_images(dropping(3)?)?;
        assert_eq!(before.image_report()?, after.image_report()?);
        assert_eq!(before.bytes, after.bytes);
        assert_eq!(
            serde_json::to_value(before.snapshot())?,
            serde_json::to_value(after.snapshot())?
        );
        let (seen, changed) = after.changed_rows(0);
        assert_eq!((seen, changed.len(), after.changed_rows(seen).1.len()), (3, 3, 0));
        Ok(())
    }

    #[test]
    fn retained_suffix_is_independent_of_batching() -> Result<(), Box<dyn std::error::Error>> {
        for keep in 0..=9 {
            let mut one = HistoryLog::new(Default::default())?;
            let mut many = HistoryLog::new(Default::default())?;
            one.configure_images(dropping(keep)?)?;
            many.configure_images(dropping(keep)?)?;
            one.append((1..=4).map(input).collect::<Result<_, _>>()?)?;
            for id in 1..=4 {
                many.append(vec![input(id)?])?;
            }
            assert_eq!(one.persisted_images(), many.persisted_images());
            assert_eq!(one.persisted_images(), 8_usize.saturating_sub(usize::try_from(keep)?));
            assert_eq!(one.image_report()?, many.image_report()?);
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
