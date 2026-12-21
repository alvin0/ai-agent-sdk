use super::{Images, Js, JsResult};
use crate::js_glue::{agent::overlay, sync_policy};
use serde_json::{Value, json};

impl<J: Js> Images<J> {
    pub(super) fn count_images(&self, value: J::Value) -> JsResult<J> {
        let js = self.js;
        Ok(js.number(self.total(&value)?))
    }

    pub(super) fn event(&self, source: J::Value, limit: J::Value) -> JsResult<J> {
        self.packet("event", self.event_window(source, limit)?)
    }

    pub(super) fn event_window(
        &self,
        source: J::Value,
        limit: J::Value,
    ) -> JsResult<J, (J::Value, crate::image_retention::ImageRetentionSummary)> {
        use crate::image_retention::{ImageRetentionWindow, image_retention_window};
        let js = self.js;
        let n = number(js, &limit);
        if n < 1. {
            return self.project_window("event", source, 0.);
        }
        let count = self.total(&source)?;
        let window = image_retention_window(count, n, ImageRetentionWindow::PruneUpTo);
        if window > 0. {
            let kind = js.get_static(&source, "kind")?;
            if js.equal(&kind, &js.string("tool-result")) {
                // Its receipt duplicates part of the message but adds separate
                // context. Preserve the independent projection and byte fold.
                let projected = self.project_as("event", source, (limit, js.string("historyRetainEventImages")))?;
                let metrics = js.get_static(&projected, "metrics")?;
                return Ok((
                    js.get_static(&projected, "event")?,
                    crate::image_retention::ImageRetentionSummary {
                        images_pruned: number(js, &js.get_static(&metrics, "imagesPruned")?),
                        bytes_saved: number(js, &js.get_static(&metrics, "bytesSaved")?),
                        serialized_bytes_delta: number(js, &js.get_static(&projected, "serializedBytesDelta")?),
                    },
                ));
            }
            if js.equal(&kind, &js.string("user")) || js.equal(&kind, &js.string("assistant")) {
                return self.project_window("event", source, window);
            }
        }
        self.project_window("event", source, 0.)
    }

    pub(super) fn prune_snapshot(&self, entries: J::Value) -> JsResult<J> {
        let js = self.js;
        let mut counts = Vec::new();
        for entry in js.elements(&entries)? {
            counts.push(self.count_images(js.get_static(&entry, "event")?)?);
        }
        let input_counts = js.array(&counts)?;
        let metrics = self.prune(
            &input_counts,
            (js.get_static(&self.policy, "keepLatest")?, true),
            |index, count| {
                let entry = js.get(&entries, &index.to_string())?;
                let result = self.event(js.get_static(&entry, "event")?, count)?;
                let metrics = js.get_static(&result, "metrics")?;
                let removed = number(js, &js.get_static(&metrics, "imagesPruned")?);
                if removed > 0.0 {
                    let row = overlay(js, entry, &[("event", js.get_static(&result, "event")?)])?;
                    js.set(&entries, &index.to_string(), &row)?;
                    let previous = js.get(&input_counts, &index.to_string())?;
                    js.set(
                        &input_counts,
                        &index.to_string(),
                        &js.number(number(js, &previous) - removed),
                    )?;
                }
                self.metrics(&result)
            },
        )?;
        let persisted = self.freeze(js.record(&[
            ("imagesPruned", js.get_static(&metrics, "imagesPruned")?),
            ("bytesSaved", js.get_static(&metrics, "bytesSaved")?),
        ])?)?;
        js.record(&[("persistedMetrics", persisted), ("imageCounts", input_counts)])
    }

    pub(super) fn prune_events(
        &self,
        counts: J::Value,
        (limit, latest): (J::Value, J::Value),
        payload: J::Value,
    ) -> JsResult<J> {
        let js = self.js;
        self.prune(&counts, (limit, js.truthy(&latest)), |index, count| {
            let index = js.number(f64::from(index));
            let event = js.invoke(&payload, &js.undefined(), std::slice::from_ref(&index))?;
            let result = self.event(event, count)?;
            let removed = js.get_static(&js.get_static(&result, "metrics")?, "imagesPruned")?;
            if number(js, &removed) > 0.0 {
                js.invoke(
                    &payload,
                    &js.undefined(),
                    &[index, js.get_static(&result, "event")?, removed],
                )?;
            }
            self.metrics(&result)
        })
    }

    fn prune(
        &self,
        counts: &J::Value,
        (limit, latest): (J::Value, bool),
        mut effect: impl FnMut(u32, J::Value) -> JsResult<J, Value>,
    ) -> JsResult<J> {
        let js = self.js;
        let zero = number(js, &limit) == 0.0 && !latest;
        let result = if zero {
            json!({"imagesPruned": 0, "bytesSaved": 0, "byteDelta": 0})
        } else {
            let input = json!({"counts": sync_policy::encode(js, counts.clone())?,
                "limit":sync_policy::encode(js, limit.clone())?, "keepLatest": latest});
            sync_policy::agent(js, "historyPrune", &input, |_, payload| {
                let index = payload
                    .get(0)
                    .and_then(Value::as_u64)
                    .and_then(|index| u32::try_from(index).ok())
                    .ok_or_else(|| js.error("RangeError", "Invalid history image index"))?;
                let count = sync_policy::decode(js, payload.get(1).cloned().unwrap_or(Value::Null))?;
                effect(index, count)
            })?
        };
        sync_policy::decode(js, result)
    }

    fn metrics(&self, result: &J::Value) -> JsResult<J, Value> {
        let js = self.js;
        let metrics = js.get_static(result, "metrics")?;
        Ok(json!([
            sync_policy::encode(js, js.get_static(&metrics, "imagesPruned")?)?,
            number(js, &js.get_static(&metrics, "bytesSaved")?),
            number(js, &js.get_static(result, "serializedBytesDelta")?)
        ]))
    }
}

fn number<J: Js>(js: J, value: &J::Value) -> f64 {
    js.numeric(value).unwrap_or(f64::NAN)
}

pub(super) fn pre_limits<J: Js>(js: J, limits: &J::Value) -> JsResult<J> {
    let max_entries = number(js, &js.get_static(limits, "maxEntries")?).max(100_000.0);
    let max_entry = number(js, &js.get_static(limits, "maxEntryBytes")?).max(16_777_216.0);
    let max_bytes = number(js, &js.get_static(limits, "maxBytes")?)
        .max(134_217_728.0)
        .max(max_entry);
    super::super::session::freeze(
        js,
        js.record(&[
            ("maxEntries", js.number(max_entries)),
            ("maxEntryBytes", js.number(max_entry)),
            ("maxBytes", js.number(max_bytes)),
        ])?,
    )
}

pub(super) fn allocate<J: Js>(js: J, old: J::Value, new: J::Value, keep: J::Value) -> JsResult<J> {
    let [old, new] =
        crate::image_retention::allocate_history_image_overflow(number(js, &old), number(js, &new), number(js, &keep));
    js.record(&[("oldPrune", js.number(old)), ("newPrune", js.number(new))])
}
