use super::{Js, JsResult, Queue};
use crate::js_glue::callback::bind_callback;

impl<J: Js> Queue<J> {
    pub(super) fn publish_batch(&self, batch: J::Value, op: &str) -> JsResult<J> {
        let j = self.j;
        let hold = matches!(op, "hold" | "batch");
        // Team members normally leave the events in their Rust queue.
        let batch = if hold && j.is_undefined(&batch) && !j.truthy(&self.get("stopped")?) {
            let queued = j.call_static(&self.events, "take", &[])?;
            if !j.truthy(&queued) || j.equal(&queued, &j.string("null")) {
                return self.notify(batch);
            }
            self.set("readable", &j.boolean(false))?;
            j.parse(queued)?
        } else {
            batch
        };
        if j.nullish(&batch) {
            // Team events may already be in Rust's queue behind this announcement.
            if !hold {
                self.announce()?;
            }
            return self.notify(batch);
        }
        let pending = self.get("pendingEvent")?;
        if !j.is_undefined(&pending) {
            let first = j.get_static(&batch, "0")?;
            let hook = j.opt_get_static(&first, "hookEventName")?;
            if !j.equal(&hook, &j.string("PreToolUse")) {
                self.release(&pending)?;
            }
        }
        if hold {
            let call = j.call_static(&batch, "at", &[j.number(-1.)])?;
            self.hold(call, op == "batch")?;
            return self.notify(j.call_static(&batch, "slice", &[j.number(0.), j.number(-1.)])?);
        }
        self.notify(batch)
    }

    // A fast policy can speak before the announcement. A suspended handler must
    // still let the consumer see the call, even if it waits for that very event.
    fn hold(&self, call: J::Value, batch: bool) -> JsResult<J, ()> {
        let j = self.j;
        let data = j.array(&[self.state.clone(), call.clone()])?;
        let release = bind_callback(j, &data, move |[data, _, _]| {
            let [state, call] = j.read_slots(&data, ["0", "1"])?;
            let events = j.get_static(&state, "events")?;
            let queue = Queue { j, state, events };
            if j.equal(&queue.get("pendingEvent")?, &call) {
                queue.release(&call)?;
            }
            Ok(j.undefined())
        })?;
        self.set("pendingEvent", &call)?;
        self.set("notification", &j.string("pending"))?;
        // The lifecycle adapter starts as the reader takes the last span, after the result.
        if batch {
            let handoff = bind_callback(j, &release, move |[event, ..]| {
                j.microtask(&event)?;
                Ok(j.undefined())
            })?;
            return self.set("afterListen", &handoff);
        }
        let data = j.array(&[self.state.clone(), release])?;
        let schedule = bind_callback(j, &data, move |[data, _, _]| {
            let [state, release] = j.read_slots(&data, ["0", "1"])?;
            j.set_static(&state, "afterListen", &j.undefined())?;
            j.set_static(&state, "beforeListen", &release)?;
            // Start the grace period only after earlier events have been heard.
            let mut turn = j.call_static(&j.global_value("Promise")?, "resolve", &[])?;
            for _ in 0..32 {
                turn = j.call_static(&turn, "then", &[])?;
            }
            j.call_static(&turn, "then", &[release])
        })?;
        self.set("afterListen", &schedule)
    }

    pub(super) fn announce(&self) -> JsResult<J, ()> {
        let pending = self.get("pendingEvent")?;
        if !self.j.is_undefined(&pending) {
            self.release(&pending)?;
        }
        Ok(())
    }

    fn release(&self, call: &J::Value) -> JsResult<J> {
        let j = self.j;
        self.set("pendingEvent", &j.undefined())?;
        self.set("beforeListen", &j.undefined())?;
        self.set("afterListen", &j.undefined())?;
        self.set("notification", &j.undefined())?;
        self.notify(j.array(std::slice::from_ref(call))?)
    }
}

impl<J: Js> Queue<J> {
    /// Only the unfinished part of the current packet can be superseded by the abort.
    pub(super) fn interrupted(&self, args: &J::Value) -> JsResult<J> {
        let j = self.j;
        let [event, batch, offset] = j.read_slots(args, ["3", "4", "5"])?;
        if !j.equal(&event, &j.string("usage")) {
            return Ok(batch);
        }
        let mut output = j.elements(&j.call_static(&batch, "slice", &[j.number(0.), offset.clone()])?)?;
        let rest = j.call_static(&batch, "slice", &[offset])?;
        let mut closed = false;
        for item in j.elements(&rest)? {
            let kind = j.text(&j.get_static(&item, "type")?).unwrap_or_default();
            if closed && kind == "assistant-message" {
                break;
            }
            if closed {
                return Ok(batch);
            }
            let field = match kind.as_str() {
                "span-end" => {
                    closed = true;
                    ("status", j.string("aborted"))
                }
                "text-end" => ("incomplete", j.boolean(true)),
                _ => return Ok(batch),
            };
            let copy = j.object()?;
            j.spread(&copy, item)?;
            j.extend(&copy, &[field])?;
            output.push(copy);
        }
        j.array(&output)
    }
}
