mod eviction;

use super::{Exporter, Js, JsResult, Scope, promise};
use std::{cell::RefCell, rc::Rc};

impl<J: Js> Exporter<J> {
    pub(super) fn transaction(
        &self,
        (database, stores): (J::Value, &[&str]),
        (operation, input, message): (&str, J::Value, &str),
        effects: J::Value,
    ) -> JsResult<J> {
        let js = self.js;
        let stores = stores.iter().map(|name| js.string(name)).collect::<Vec<_>>();
        self.hook(
            "writeTransaction",
            &[
                database,
                js.array(&stores)?,
                js.string(operation),
                input,
                js.string(message),
                effects,
            ],
        )
    }

    fn effect(&self, name: &str, invoke: impl Fn(J::Value) -> JsResult<J> + 'static) -> JsResult<J> {
        let js = self.js;
        js.array(&[js.string(name), js.function(move |[input, _, _]| invoke(input))?])
    }

    pub(super) fn write_item(
        self: &Rc<Self>,
        database: J::Value,
        identity: J::Value,
        payload: J::Value,
    ) -> JsResult<J> {
        let js = self.js;
        let input = js.record(&[
            ("identity", identity.clone()),
            ("payloadJson", payload.clone()),
            ("maxEvents", self.max_events.clone()),
            ("maxBytes", self.max_bytes.clone()),
        ])?;
        let state = Rc::clone(self);
        let effects = js.function(move |[txn, _, _]| state.stage_effects(txn, identity.clone(), payload.clone()))?;
        self.transaction(
            (database, &["events", "batches", "meta"]),
            ("browser.stage", input, "browser observation staging failed"),
            effects,
        )
    }

    fn stage_effects(self: &Rc<Self>, txn: J::Value, identity: J::Value, payload: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = Rc::clone(self);
        let events = js.call(&txn, "objectStore", &[js.string("events")])?;
        let meta = js.call(&txn, "objectStore", &[js.string("meta")])?;
        let read_events = events.clone();
        let read_meta = meta.clone();
        let read = self.effect("readStage", move |_| {
            let state = Rc::clone(&state);
            let (events, meta, identity) = (read_events.clone(), read_meta.clone(), identity.clone());
            promise(js, |scope| state.read_stage(scope, (events, meta), identity))
        })?;
        let state = Rc::clone(self);
        let evict = self.effect("evict", move |usage| {
            let bytes = state.hook("serializedBytes", std::slice::from_ref(&payload))?;
            let state = Rc::clone(&state);
            let txn = txn.clone();
            promise(js, |scope| state.evict(scope, txn, (usage, bytes)))
        })?;
        let put = self.effect("putStage", move |input| {
            js.call(&events, "add", &[js.get(&input, "event")?])?;
            js.call(&meta, "put", &[js.get(&input, "usage")?])?;
            Ok(js.undefined())
        })?;
        js.array(&[read, evict, put])
    }

    async fn read_stage(
        self: Rc<Self>,
        scope: Scope<J>,
        (events, meta): (J::Value, J::Value),
        identity: J::Value,
    ) -> JsResult<J> {
        let js = self.js;
        let index = js.call(&events, "index", &[js.string("eventId")])?;
        let id = self.hook("requestValue", &[js.call(&index, "get", &[js.get(&identity, "id")?])?])?;
        let key = js.array(&[js.get(&identity, "runId")?, js.get(&identity, "sequence")?])?;
        let entry = self.hook("requestValue", &[js.call(&events, "get", &[key])?])?;
        let usage = self.hook("requestValue", &[js.call(&meta, "get", &[js.string("usage")])?])?;
        let all = js.call(&js.global_value("Promise")?, "all", &[js.array(&[id, entry, usage])?]);
        let rows = scope.wait_result(all).await?;
        js.record(&[
            ("sameId", js.get(&rows, "0")?),
            ("sameKey", js.get(&rows, "1")?),
            ("usage", js.get(&rows, "2")?),
        ])
    }

    pub(super) fn assign(
        self: &Rc<Self>,
        database: J::Value,
        (id, created): (J::Value, J::Value),
        items: J::Value,
    ) -> JsResult<J> {
        let js = self.js;
        let input = js.record(&[("batchId", id.clone()), ("createdAt", created)])?;
        let state = Rc::clone(self);
        let effects = js.function(move |[txn, _, _]| state.assign_effects(txn, id.clone(), items.clone()))?;
        self.transaction(
            (database, &["events", "batches"]),
            ("browser.assign", input, "browser observation batch commit failed"),
            effects,
        )
    }

    fn assign_effects(self: &Rc<Self>, txn: J::Value, id: J::Value, items: J::Value) -> JsResult<J> {
        let js = self.js;
        let batch = self.hook("batchEffects", &[txn])?;
        let read_batch = js.array(&[js.string("readBatch"), js.get(&batch, "readBatch")?])?;
        let state = Rc::clone(self);
        let submitted_items = items.clone();
        let submitted = self.effect("submitted", move |_| state.submitted(&submitted_items))?;
        let state = Rc::clone(self);
        let iterator = RefCell::new(None);
        let next = self.effect("nextIdentity", move |_| state.next_identity(&iterator, &items))?;
        let records = js.new_instance("Map", &[])?;
        let read = self.read_effect(&batch, records.clone())?;
        let put = self.effect("putBatch", move |input| {
            let batches = js.get(&batch, "batches")?;
            let events = js.get(&batch, "events")?;
            js.call(&batches, "add", std::slice::from_ref(&input))?;
            for event_id in js.elements(&js.get(&input, "eventIds")?)? {
                let value = js.object()?;
                js.spread(&value, js.call(&records, "get", &[event_id])?)?;
                js.set(&value, "batchId", &id)?;
                js.call(&events, "put", &[value])?;
            }
            Ok(js.undefined())
        })?;
        js.array(&[read_batch, submitted, next, read, put])
    }

    fn read_effect(&self, batch: &J::Value, records: J::Value) -> JsResult<J> {
        let js = self.js;
        let read_event = js.get(batch, "readEvent")?;
        self.effect("readEvent", move |id| {
            let read = js.invoke(&read_event, &js.undefined(), &[id]);
            let records = records.clone();
            promise(js, |scope| async move {
                let event = scope.wait_result(read).await?;
                retain_event(js, &records, event)
            })
        })
    }

    fn submitted(self: &Rc<Self>, items: &J::Value) -> JsResult<J> {
        let js = self.js;
        let state = Rc::clone(self);
        let map = js.function(move |[item, _, _]| js.get(&state.hook("itemIdentity", &[item])?, "id"))?;
        js.call(items, "map", &[map])
    }

    fn next_identity(&self, iterator: &RefCell<Option<J::Value>>, items: &J::Value) -> JsResult<J> {
        let js = self.js;
        let held = iterator.borrow().clone();
        let iterator = if let Some(held) = held {
            held
        } else {
            let symbol = js.get(&js.global_value("Symbol")?, "iterator")?;
            let next = js.call(&js.global_value("Reflect")?, "get", &[items.clone(), symbol])?;
            let next = js.invoke(&next, items, &[])?;
            iterator.replace(Some(next.clone()));
            next
        };
        let next = js.call(&iterator, "next", &[])?;
        if js.truthy(&js.get(&next, "done")?) {
            Ok(js.null())
        } else {
            self.hook("itemIdentity", &[js.get(&next, "value")?])
        }
    }
}

fn retain_event<J: Js>(js: J, records: &J::Value, event: J::Value) -> JsResult<J> {
    if js.is_undefined(&event) {
        return Ok(js.null());
    }
    let id = js.get(&event, "eventId")?;
    js.call(records, "set", &[id.clone(), event.clone()])?;
    js.record(&[("eventId", id), ("order", js.get(&event, "order")?)])
}
