use super::{History, Js, JsResult, freeze, get_at, number};
use crate::js_glue::{callback::bind_callback, executor_codec::effect_id};

impl<J: Js> History<J> {
    pub(super) fn apply_images(&self, policy: J::Value, counts: J::Value) -> JsResult<J> {
        let js = self.js;
        if !js.is_undefined(&policy) && js.equal(&policy, &self.get("retention")?) {
            return Ok(js.undefined());
        }
        self.set("retention", &policy)?;
        self.journal.borrow_mut().reset_images();
        if js.is_undefined(&policy) {
            return Ok(js.undefined());
        }
        let drop_pruned = persists(js, &policy)?;
        let counts = if js.nullish(&counts) {
            let map = js.function(move |[entry, _, _]| js.get_static(&entry, "event"))?;
            self.count_events(js.call_static(&self.get("log")?, "map", &[map])?)?
        } else {
            counts
        };
        self.add_images(&js.number(1.0), &counts, drop_pruned)?;
        if drop_pruned {
            let retained = self.retained();
            let count = crate::image_retention::image_retention_window(
                retained,
                number(js, &js.get_static(&policy, "keepLatest")?),
                crate::image_retention::ImageRetentionWindow::KeepLatest,
            );
            let plan = self.plan_stored(js.number(count.max(0.0)), policy)?;
            self.commit_updates(&js.get_static(&plan, "updates")?)?;
            let delta = number(js, &js.get_static(&plan, "storedByteDelta")?);
            let pruned = effect_id(js, &js.get_static(&plan, "prunedImages")?)?;
            let bytes = number(js, &js.get_static(&plan, "bytesSaved")?);
            let mut journal = self.journal.borrow_mut();
            journal.subtract_bytes(delta);
            journal.remove_images(pruned);
            journal.retain_metrics(true, f64::from(pruned), bytes);
        }
        Ok(js.undefined())
    }

    pub(super) fn image_snapshot(&self) -> JsResult<J> {
        let js = self.js;
        let policy = self.get("retention")?;
        if js.is_undefined(&policy) {
            return Ok(js.undefined());
        }
        let [
            retained,
            request_images,
            request_bytes,
            persisted_images,
            persisted_bytes,
        ] = self.journal.borrow().image_metrics().map(|value| js.number(value));
        freeze(
            js,
            js.record_static(&[
                ("keepLatest", js.get_static(&policy, "keepLatest")?),
                ("persist", js.get_static(&policy, "persist")?),
                ("imagesRetained", retained),
                ("imagesPruned", request_images.clone()),
                ("bytesSaved", request_bytes.clone()),
                ("requestImagesPruned", request_images),
                ("requestBytesSaved", request_bytes),
                ("persistedImagesPruned", persisted_images),
                ("persistedBytesSaved", persisted_bytes),
            ])?,
        )
    }

    pub(super) fn record_images(&self, metrics: &J::Value) -> JsResult<J> {
        if !self.js.is_undefined(&self.get("retention")?) {
            self.retain_metrics(false, metrics)?;
        }
        Ok(self.js.undefined())
    }

    pub(super) fn retain_metrics(&self, persisted: bool, metrics: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let images = number(js, &js.get_static(metrics, "imagesPruned")?);
        let bytes = number(js, &js.get_static(metrics, "bytesSaved")?);
        self.journal.borrow_mut().retain_metrics(persisted, images, bytes);
        Ok(())
    }

    fn count_events(&self, events: J::Value) -> JsResult<J> {
        let js = self.js;
        js.call_static(&events, "map", &[js.get_static(&self.api, "countImages")?])
    }

    fn retained(&self) -> f64 {
        let [retained, ..] = self.journal.borrow().image_metrics();
        retained
    }

    pub(super) fn plan_batch(&self, writes: &J::Value) -> JsResult<J> {
        let js = self.js;
        let policy = self.get("retention")?;
        let events = self.api("readHistoryEvents", std::slice::from_ref(writes))?;
        if !persists(js, &policy)? {
            let result = js.record_static(&[("events", events), ("updates", js.array(&[])?)])?;
            for key in [
                "bytesSaved",
                "storedByteDelta",
                "prunedImages",
                "newImagesPruned",
                "newBytesSaved",
            ] {
                js.define(&result, key, &js.number(0.0))?;
            }
            return Ok(result);
        }
        let counts = self.count_events(events.clone())?;
        let added = js.elements(&counts)?.iter().map(|n| number(js, n)).sum();
        let [old, new] = crate::image_retention::allocate_history_image_overflow(
            self.retained(),
            added,
            number(js, &js.get_static(&policy, "keepLatest")?),
        );
        let stored = self.plan_stored(js.number(old), policy.clone())?;
        js.set_static(&stored, "events", &events)?;
        if new == 0. {
            js.set_static(&stored, "newImagesPruned", &js.number(0.))?;
            js.set_static(&stored, "newBytesSaved", &js.number(0.))?;
            return Ok(stored);
        }
        let update = bind_callback(js, &events, move |[events, index, event]| {
            if !js.is_undefined(&event) {
                let reflect = js.global_value("Reflect")?;
                js.call_static(&reflect, "set", &[events.clone(), index.clone(), event])?;
            }
            get_at(js, &events, index)
        })?;
        let metrics = self.api(
            "pruneEvents",
            &[counts, js.number(new), js.boolean(false), policy, update],
        )?;

        js.set_static(&stored, "newImagesPruned", &js.get_static(&metrics, "imagesPruned")?)?;
        js.set_static(&stored, "newBytesSaved", &js.get_static(&metrics, "bytesSaved")?)?;
        Ok(stored)
    }

    fn plan_stored(&self, count: J::Value, policy: J::Value) -> JsResult<J> {
        let js = self.js;
        let count_value = effect_id(js, &count)?;
        // The journal already bounds each row. Consume these slots directly
        // without reconstructing the plan as a JS array and running historyPrune again.
        let slots = self.journal.borrow().stored_image_plan(count_value);
        let log = self.get("log")?;
        let mut updates = Vec::new();
        let mut pruned = 0.;
        let mut saved = 0.;
        let mut delta = 0.;
        for pair in slots.as_chunks::<2>().0 {
            let seq = f64::from(pair[0]);
            let current = get_at(js, &log, js.number(seq - 1.))?;
            let event = js.get_static(&current, "event")?;
            let api = self.api("historyImageEffects", &[])?;
            let (event, summary) =
                crate::js_glue::image_host::stored(js, (api, policy.clone()), event, f64::from(pair[1]))?;
            pruned += summary.images_pruned;
            saved += summary.bytes_saved;
            delta += summary.serialized_bytes_delta;
            if summary.images_pruned > 0. {
                let replacement = super::super::agent::overlay(js, current, &[("event", event)])?;
                let entry = self.api("deepFreeze", &[replacement])?;
                updates.push(js.record_static(&[("seq", js.number(seq)), ("entry", entry)])?);
            }
        }
        js.record_static(&[
            ("updates", js.array(&updates)?),
            ("prunedImages", js.number(pruned)),
            ("bytesSaved", js.number(saved)),
            ("storedByteDelta", js.number(delta)),
        ])
    }

    pub(super) fn commit_updates(&self, updates: &J::Value) -> JsResult<J> {
        let js = self.js;
        let updates = js.elements(updates)?;
        if !updates.is_empty() {
            self.api("invalidateJournalRange", &[self.get("owner")?])?;
        }
        let log = self.get("log")?;
        for update in updates {
            let seq = number(js, &js.get_static(&update, "seq")?);
            js.call_static(
                &js.global_value("Reflect")?,
                "set",
                &[log.clone(), js.number(seq - 1.0), js.get_static(&update, "entry")?],
            )?;
        }
        Ok(js.undefined())
    }

    pub(super) fn commit_retention(&self, plan: &J::Value, rows: &J::Value) -> JsResult<J> {
        let js = self.js;
        let retention = self.get("retention")?;
        if js.is_undefined(&retention) {
            return Ok(js.undefined());
        }
        let drop = persists(js, &retention)?;
        if drop {
            let pruned = effect_id(js, &js.get_static(plan, "prunedImages")?)?;
            self.journal.borrow_mut().remove_images(pruned);
        }
        let seq = js.get_static(&js.get_static(rows, "0")?, "seq")?;
        let counts = self.count_events(self.api("readHistoryEvents", std::slice::from_ref(rows))?)?;
        self.add_images(&seq, &counts, drop)?;
        if drop {
            let images = number(js, &js.get_static(plan, "prunedImages")?)
                + number(js, &js.get_static(plan, "newImagesPruned")?);
            let bytes =
                number(js, &js.get_static(plan, "bytesSaved")?) + number(js, &js.get_static(plan, "newBytesSaved")?);
            self.journal.borrow_mut().retain_metrics(true, images, bytes);
        }
        Ok(js.undefined())
    }
}

fn persists<J: Js>(js: J, policy: &J::Value) -> JsResult<J, bool> {
    Ok(js.equal(
        &js.opt_get_static(policy, "persist")?,
        &js.string(crate::run_engine::retention::ImagePersistence::DropPruned.kind()),
    ))
}
