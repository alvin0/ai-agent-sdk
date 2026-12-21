use super::Exporter;
use crate::js_glue::{
    Js, JsResult,
    promise::{Deferred, Scope, settle},
};
use std::rc::Rc;

struct Cursor<J: Js> {
    exporter: Rc<Exporter<J>>,
    usage: J::Value,
    bytes: J::Value,
    batches: J::Value,
    resolve: J::Value,
    reject: J::Value,
}

impl<J: Js> Exporter<J> {
    pub(super) async fn evict(
        self: Rc<Self>,
        scope: Scope<J>,
        txn: J::Value,
        (usage, bytes): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let candidates = self.policy("browser.evictable", js.null())?;
        for priority in js.elements(&candidates)? {
            if self.fits(&usage, &bytes)? {
                break;
            }
            scope
                .wait_result(self.evict_priority(&txn, (&usage, &bytes), priority))
                .await?;
        }
        Ok(usage)
    }

    fn fits(&self, usage: &J::Value, bytes: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        let input = js.record(&[
            ("eventCount", js.get(usage, "eventCount")?),
            ("totalBytes", js.get(usage, "totalBytes")?),
            ("incomingBytes", bytes.clone()),
            ("maxEvents", self.max_events.clone()),
            ("maxBytes", self.max_bytes.clone()),
        ])?;
        Ok(js.truthy(&self.policy("browser.fits", input)?))
    }

    fn evict_priority(
        self: &Rc<Self>,
        txn: &J::Value,
        (usage, bytes): (&J::Value, &J::Value),
        priority: J::Value,
    ) -> JsResult<J> {
        let js = self.js;
        let Deferred {
            promise,
            resolve,
            reject,
        } = Deferred::new(js)?;
        let events = js.call(txn, "objectStore", &[js.string("events")])?;
        let batches = js.call(txn, "objectStore", &[js.string("batches")])?;
        let range = js.call(
            &js.global_value("IDBKeyRange")?,
            "bound",
            &[
                js.array(&[priority.clone(), js.number(0.0)])?,
                js.array(&[priority, js.number(9_007_199_254_740_991.0)])?,
            ],
        )?;
        let index = js.call(&events, "index", &[js.string("priorityOrder")])?;
        let request = js.call(&index, "openCursor", &[range])?;
        let state = Rc::new(Cursor {
            exporter: Rc::clone(self),
            usage: usage.clone(),
            bytes: bytes.clone(),
            batches,
            resolve,
            reject,
        });
        let run = Rc::clone(&state);
        let success = js.function(move |[event, _, _]| run.advance(&event))?;
        state.watch(&request, success, "IndexedDB eviction cursor failed")?;
        Ok(promise)
    }
}

impl<J: Js> Cursor<J> {
    fn advance(self: &Rc<Self>, event: &J::Value) -> JsResult<J> {
        let js = self.exporter.js;
        let request = js.get(event, "target")?;
        let result = (|| {
            let cursor = js.get(&request, "result")?;
            if js.nullish(&cursor) || self.exporter.fits(&self.usage, &self.bytes)? {
                self.finish(&request, Ok(js.undefined()))?;
            } else {
                self.delete(cursor)?;
            }
            Ok(())
        })();
        if let Err(error) = result {
            self.finish(&request, Err(error))?;
        }
        Ok(js.undefined())
    }

    fn finish(&self, request: &J::Value, result: JsResult<J>) -> JsResult<J, ()> {
        let js = self.exporter.js;
        js.set(request, "onsuccess", &js.null())?;
        js.set(request, "onerror", &js.null())?;
        settle(js, &self.resolve, &self.reject, result);
        Ok(())
    }

    fn watch(self: &Rc<Self>, request: &J::Value, success: J::Value, error_message: &'static str) -> JsResult<J, ()> {
        let js = self.exporter.js;
        let state = Rc::clone(self);
        let failure = js.function(move |[event, _, _]| {
            let request = js.get(&event, "target")?;
            let original = js.get(&request, "error")?;
            let error = if js.nullish(&original) {
                js.error("Error", error_message)
            } else {
                js.throw(original)
            };
            state.finish(&request, Err(error))?;
            Ok(js.undefined())
        })?;
        js.set(request, "onerror", &failure)?;
        js.set(request, "onsuccess", &success)
    }

    fn delete(self: &Rc<Self>, cursor: J::Value) -> JsResult<J, ()> {
        let js = self.exporter.js;
        let record = js.get(&cursor, "value")?;
        let deletion = js.call(&cursor, "delete", &[])?;
        self.watch(&deletion, js.null(), "IndexedDB event eviction failed")?;
        let update = self.exporter.policy(
            "browser.evictionUsage",
            js.record(&[("usage", self.usage.clone()), ("bytes", js.get(&record, "bytes")?)])?,
        )?;
        js.call(&js.global_value("Object")?, "assign", &[self.usage.clone(), update])?;
        let batch_id = js.get(&record, "batchId")?;
        if js.is_undefined(&batch_id) {
            js.call(&cursor, "continue", &[])?;
            return Ok(());
        }
        let request = js.call(&self.batches, "get", std::slice::from_ref(&batch_id))?;
        let state = Rc::clone(self);
        let read = js.function(move |[event, _, _]| {
            let source = js.get(&event, "target")?;
            let result = state.update_batch(&source, &cursor, (&record, &batch_id));
            if let Err(error) = result {
                state.finish(&source, Err(error))?;
            }
            Ok(js.undefined())
        })?;
        self.watch(&request, read, "IndexedDB batch eviction failed")
    }

    fn update_batch(
        self: &Rc<Self>,
        request: &J::Value,
        cursor: &J::Value,
        (record, batch_id): (&J::Value, &J::Value),
    ) -> JsResult<J, ()> {
        let js = self.exporter.js;
        let batch = js.get(request, "result")?;
        if js.is_undefined(&batch) {
            js.call(cursor, "continue", &[])?;
            return Ok(());
        }
        let ids = self.exporter.policy(
            "browser.evictEvent",
            js.record(&[
                ("eventIds", js.get(&batch, "eventIds")?),
                ("eventId", js.get(record, "eventId")?),
            ])?,
        )?;
        let request = if js.truthy(&js.get(&ids, "length")?) {
            let value = js.object()?;
            js.spread(&value, batch)?;
            js.set(&value, "eventIds", &ids)?;
            js.call(&self.batches, "put", &[value])?
        } else {
            js.call(&self.batches, "delete", std::slice::from_ref(batch_id))?
        };
        let cursor = cursor.clone();
        let state = Rc::clone(self);
        let proceed = js.function(move |[event, _, _]| {
            if let Err(error) = js.call(&cursor, "continue", &[]) {
                let source = js.get(&event, "target")?;
                state.finish(&source, Err(error))?;
            }
            Ok(js.undefined())
        })?;
        self.watch(&request, proceed, "IndexedDB batch eviction update failed")
    }
}
