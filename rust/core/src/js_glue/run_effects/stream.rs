//! Stream errors are constructed only on failure. Read live constructors and
//! Object.assign in the same order as the host, after diagnostic extraction.
mod delivery;
mod pending;
use super::{Js, JsResult};

pub(super) fn rejected<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let error = js.get_static(args, "1")?;
    if js.is_instance(&error, &js.get_static(args, "2")?)? {
        js.get_static(&error, "report")
    } else {
        Err(js.throw(error))
    }
}

pub(super) fn failure<J: Js>(js: J, args: &J::Value, operation: &str) -> JsResult<J> {
    let (message, code) = match operation {
        "abortStream" => ("Agent run was aborted", js.get_static(args, "1")?),
        "sealStream" => (
            "Runtime close sealed an unsettled agent run",
            js.string("RUNTIME_OPERATION_ABORTED"),
        ),
        "stopStream" => ("agent event consumer stopped", js.undefined()),
        _ => return Err(js.error("Error", "Unknown stream failure")),
    };
    let global = js.global()?;
    let error = js.construct(&js.get_static(&global, "Error")?, &[js.string(message)])?;
    if js.is_undefined(&code) {
        return Ok(error);
    }
    let object = js.get_static(&global, "Object")?;
    let assign = js.get_static(&object, "assign")?;
    js.invoke(&assign, &object, &[error, js.record_static(&[("code", code)])?])
}

// The JS owner keeps the queue and resolver reachable without rooting an
// abandoned iterator through a native callback. Borrow it for one transition.
struct Queue<J: Js> {
    j: J,
    state: J::Value,
    events: J::Value,
}
pub(super) fn queue<J: Js>(j: J, args: &J::Value) -> JsResult<J> {
    let [state, operation] = j.read_slots(args, ["1", "2"])?;
    let events = j.get_static(&state, "events")?;
    let q = Queue { j, state, events };
    match j.text(&operation).as_deref() {
        Some("read") => q.read(),
        Some("interrupted") => q.interrupted(args),
        Some("settle") => q.settle(!j.is_undefined(&q.get("failure")?)),
        Some("stop") => q.stop(args),
        Some("wait") => {
            if !j.truthy(&j.get_static(&q.events, "attached")?) {
                q.reader("add")?;
            }
            q.set("wake", &j.get_static(args, "3")?)?;
            Ok(j.undefined())
        }
        Some("closing") => {
            let inputs = j.array(&[q.get("stopped")?, q.get("closing")?, j.get_static(args, "3")?])?;
            q.set("closing", &crate::js_glue::event_buffer::closing(j, &inputs)?)?;
            Ok(j.undefined())
        }
        Some(op @ ("notify" | "pending" | "hold" | "batch" | "announce")) => {
            let [batch, packet] = j.read_slots(args, ["3", "4"])?;
            if j.truthy(&packet) && j.has(&packet, "eventAdmission")? && j.truthy(&batch) {
                return j.invoke(&q.get("windows")?, &j.undefined(), &[q.state.clone(), batch, packet]);
            }
            if op == "announce" {
                q.announce()?;
                if j.is_undefined(&batch) {
                    return Ok(j.undefined());
                }
                return q.notify(batch);
            }
            if op == "notify" {
                return q.notify(batch);
            }
            q.publish_batch(batch, op)
        }
        op => q.delivery(op, args),
    }
}

impl<J: Js> Queue<J> {
    fn get(&self, key: &'static str) -> JsResult<J> {
        self.j.get_static(&self.state, key)
    }
    fn set(&self, key: &'static str, value: &J::Value) -> JsResult<J, ()> {
        self.j.set_static(&self.state, key, value)
    }
    fn reader(&self, op: &'static str) -> JsResult<J> {
        self.j
            .call_static(&self.get("readers")?, op, std::slice::from_ref(&self.events))
    }
    fn drained(&self, value: bool) -> JsResult<J, ()> {
        let j = self.j;
        if j.truthy(&j.get_static(&self.events, "attached")?) {
            j.set_static(&j.get_static(&self.events, "attached")?, "drained", &j.boolean(value))?;
        }
        Ok(())
    }
    fn append(&self, batch: &J::Value) -> JsResult<J, ()> {
        let j = self.j;
        self.drained(false)?;
        let published = self.get("published")?;
        if j.truthy(&published) {
            crate::js_glue::iterable::for_each(j, batch, |event| {
                j.call_static(&published, "push", &[event])?;
                Ok(())
            })?;
        } else {
            self.set("published", batch)?;
        }
        Ok(())
    }
    fn notify(&self, batch: J::Value) -> JsResult<J> {
        let j = self.j;
        if !j.is_undefined(&batch) && !j.truthy(&self.get("stopped")?) {
            self.append(&batch)?;
        }
        if !j.truthy(&j.get_static(&self.events, "attached")?) {
            self.reader("delete")?;
        }
        if j.is_undefined(&batch) {
            self.set("readable", &j.boolean(true))?;
        }
        let wake = self.get("wake")?;
        self.set("wake", &j.undefined())?;
        if !j.nullish(&wake) {
            j.invoke(&wake, &j.undefined(), &[])?;
        }
        Ok(j.undefined())
    }
    fn stop(&self, args: &J::Value) -> JsResult<J> {
        let j = self.j;
        self.set("published", &j.undefined())?;
        self.set("terminalBatch", &j.string("null"))?;
        if j.truthy(&self.get("disposed")?) || j.truthy(&self.get("stopped")?) {
            return Ok(j.undefined());
        }
        self.set("stopped", &j.boolean(true))?;
        let controller = self.get("controller")?;
        let abort = j.get_static(&controller, "abort")?;
        j.invoke(&abort, &controller, &[failure(j, args, "stopStream")?])?;
        j.call_static(&self.events, "close", &[j.boolean(true)])?;
        self.notify(j.undefined())
    }
    fn settle(&self, failed: bool) -> JsResult<J> {
        let j = self.j;
        if j.truthy(&self.get("disposed")?) {
            return Ok(j.undefined());
        }
        let result = (|| {
            if failed {
                j.call_static(&self.events, "close", &[j.boolean(false)])?;
            }
            let tail = j.call_static(&self.events, "take", &[])?;
            self.set("terminalBatch", &if j.truthy(&tail) { tail } else { j.string("null") })
        })();
        self.announce()?;
        self.set("disposed", &j.boolean(true))?;
        j.opt_call_labeled(&self.events, ("free", "events.free"), &[])?;
        self.notify(j.undefined())?;
        result?;
        Ok(j.undefined())
    }
    fn read(&self) -> JsResult<J> {
        let j = self.j;
        let batch = self.get("published")?;
        if !j.is_undefined(&batch) {
            self.set("published", &j.undefined())?;
            self.drained(true)?;
            return Ok(batch);
        }
        if !j.truthy(&self.get("disposed")?) {
            if !j.truthy(&self.get("readable")?) {
                return Ok(j.string(""));
            }
            self.set("readable", &j.boolean(false))?;
            let value = j.call_static(&self.events, "take", &[])?;
            if j.truthy(&self.get("waitsForEnd")?) && j.equal(&value, &j.string("null")) {
                return Ok(j.string(""));
            }
            return Ok(value);
        }
        let batch =
            crate::js_glue::event_buffer::tail(j, &j.array(&[self.get("terminalBatch")?, self.get("closing")?])?)?;
        if j.type_of(&batch) == super::Type::String {
            self.set("terminalBatch", &j.string("null"))?;
        } else {
            self.set("closing", &j.undefined())?;
        }
        Ok(batch)
    }
}
