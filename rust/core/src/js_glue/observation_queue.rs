use super::{Js, JsResult, callback, iterable, sync_policy};
use crate::leaf::observation_queue::ObservationQueue;
use std::cell::{Cell, RefCell};

pub(super) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let options = js.get_static(args, "0")?;
    let limit = |key| -> JsResult<J, f64> { Ok(js.numeric(&js.get_static(&options, key)?).unwrap_or(f64::NAN)) };
    let core = ObservationQueue::new(
        limit("maxQueueEvents")?,
        limit("maxQueueBytes")?,
        limit("maxBatchEvents")?,
        limit("maxBatchBytes")?,
    )
    .map_err(|error| js.error("RangeError", &error.to_string()))?;
    let engine = RefCell::new(Some(core));
    let closed_bytes = Cell::new(None);
    let state = js.record_static(&[
        ("entries", js.new_instance("Map", &[])?),
        ("handles", js.new_instance("WeakMap", &[])?),
    ])?;
    callback::bind_callback(js, &state, move |[state, operation, input]| {
        let queue = Queue {
            js,
            core: &engine,
            entries: js.get_static(&state, "entries")?,
            handles: js.get_static(&state, "handles")?,
            closed_bytes: &closed_bytes,
        };
        queue.apply(&js.text(&operation).unwrap_or_default(), &input)
    })
}

struct Queue<'a, J: Js> {
    js: J,
    core: &'a RefCell<Option<ObservationQueue>>,
    entries: J::Value,
    handles: J::Value,
    closed_bytes: &'a Cell<Option<f64>>,
}

impl<J: Js> Queue<'_, J> {
    fn apply(&self, action: &str, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        match action {
            "size" => js.get_static(&self.entries, "size"),
            "bytes" => self
                .closed_bytes
                .get()
                .map_or_else(|| self.dispatch("bytes", js.undefined()), |bytes| Ok(js.number(bytes))),
            "close" => {
                let bytes = self.apply("bytes", input)?;
                self.closed_bytes.set(js.numeric(&bytes));
                self.core.replace(None);
                Ok(js.undefined())
            }
            "iterate" => js.call_static(&self.entries, "values", &[]),
            _ => self.operation(action, input),
        }
    }

    fn operation(&self, action: &str, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        let value = js.get_static(input, "0")?;
        match action {
            "add" => self.add(value),
            "delete" => self.remove(value),
            "settle" => {
                let list = js.array(&[self.handle(value)?, js.get_static(input, "1")?])?;
                self.dispatch(action, list)
            }
            "pending" => {
                let pending = self.dispatch(action, self.handle(value)?)?;
                if js.nullish(&pending) {
                    js.array(&[])
                } else {
                    Ok(pending)
                }
            }
            "get" => self.entry(self.dispatch(action, value)?),
            "admission" => {
                let selected = self.dispatch(action, value)?;
                if js.equal(&selected, &js.boolean(true)) {
                    Ok(selected)
                } else if js.nullish(&selected) {
                    Ok(js.undefined())
                } else {
                    self.entry(selected)
                }
            }
            "backlog" | "holds" => self.dispatch(action, value),
            _ => self.selection(action, input, value),
        }
    }

    fn selection(&self, action: &str, input: &J::Value, first: J::Value) -> JsResult<J> {
        let js = self.js;
        match action {
            "ids" | "checkpoint" => {
                let ids = self.dispatch(action, first)?;
                if js.nullish(&ids) {
                    Ok(js.undefined())
                } else {
                    js.new_instance("Set", &[ids])
                }
            }
            "stepIds" => {
                let ids = iterable::collect(js, &js.get_static(input, "1")?)?;
                let ids = self.dispatch(action, js.array(&[first, ids])?)?;
                js.new_instance("Set", &[ids])
            }
            "targetPending" => {
                let ids = iterable::collect(js, &first)?;
                self.dispatch(action, js.array(&[ids])?)
            }
            "select" => {
                let kind = js.text(&first).unwrap_or_default();
                let targets = iterable::collect(js, &js.get_static(input, "1")?)?;
                let results = self.dispatch(&kind, js.array(&[targets, js.get_static(input, "2")?])?)?;
                let originals = js
                    .elements(&results)?
                    .into_iter()
                    .map(|id| self.entry(id))
                    .collect::<Result<Vec<_>, _>>()?;
                js.array(&originals)
            }
            _ => Err(js.error("TypeError", "Unknown observation queue operation")),
        }
    }

    fn dispatch(&self, action: &str, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let data = sync_policy::encode(js, input)?;
        let output = self.core.borrow_mut().as_mut().map(|core| core.dispatch(action, &data));
        let output = output
            .ok_or_else(|| js.error("Error", "Observation queue is closed"))?
            .map_err(|fault| sync_policy::default_fault(js, fault))?;
        sync_policy::decode(js, output)
    }

    fn add(&self, entry: J::Value) -> JsResult<J> {
        let js = self.js;
        let event = js.get_static(&entry, "event")?;
        let props = js.record_static(&[
            ("eventId", js.get_static(&event, "eventId")?),
            ("priority", js.get_static(&event, "priority")?),
            ("sequence", js.get_static(&event, "sequence")?),
            ("runId", js.get_static(&js.get_static(&event, "correlation")?, "runId")?),
            ("bytes", js.get_static(&entry, "bytes")?),
            ("pending", iterable::collect(js, &js.get_static(&entry, "pending")?)?),
        ])?;
        let id = self.dispatch("add", props)?;
        js.call_static(&self.entries, "set", &[id.clone(), entry.clone()])?;
        js.call_static(&self.handles, "set", &[entry, id])?;
        Ok(js.undefined())
    }

    fn remove(&self, entry: J::Value) -> JsResult<J> {
        let js = self.js;
        let id = self.handle(entry)?;
        let removed = self.dispatch("delete", id.clone())?;
        if js.truthy(&removed) {
            js.call_static(&self.entries, "delete", &[id])
        } else {
            Ok(removed)
        }
    }

    fn entry(&self, id: J::Value) -> JsResult<J> {
        self.js.call_static(&self.entries, "get", &[id])
    }

    fn handle(&self, entry: J::Value) -> JsResult<J> {
        self.js.call_static(&self.handles, "get", &[entry])
    }
}
