//! An abort waits for a compaction and for the callbacks of a tool call that still run.
use super::{Args, Js, JsResult, Run};
use crate::js_glue::tool_flow;

const AUTHORIZATION: &str = "authorization";
pub(super) const EXECUTION: &str = "execution";
pub(super) const FINALIZATION: &str = "finalization";

/// The part of a tool call that an effect belongs to.
fn stage(kind: &str) -> Option<&'static str> {
    match kind {
        "toolPolicy" => Some(AUTHORIZATION),
        "prepareTool" | "startTool" | "executeTool" | "execute" | "settleTools" => Some(EXECUTION),
        "toolAfter" => Some(FINALIZATION),
        _ => None,
    }
}

impl<J: Js> Run<J> {
    /// Returns nothing when no callback of a tool runs. Without `replies` the effects did not start,
    /// but the callbacks around a permission can still run then.
    pub(super) fn linger(&self, [effects, replies, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let started = !j.is_undefined(&replies);
        let replies = if started { replies } else { j.array(&[])? };
        for effect in j.elements(&effects)? {
            let kind = j.text(&j.get_static(&effect, "kind")?).unwrap_or_default();
            if !started && matches!(kind.as_str(), "model" | "dispatchModel") {
                let timing = self.direct_timing(self.take("first")?)?;
                self.put("unsent", &timing)?;
                return Ok(j.undefined());
            }
            if !started && (kind != "toolPolicy" || !self.asks()?) {
                return Ok(j.undefined());
            }
            if matches!(kind.as_str(), "model" | "dispatchModel" | "pull" | "closeModel") {
                // EOF can detach the iterator before the abort takes its receipt.
                self.put("lastRead", &j.get_static(&replies, "0")?)?;
                return Ok(j.undefined());
            }
            if kind == "maintain" {
                return self.outlast(&replies);
            }
            if let Some(stage) = stage(&kind) {
                return self.linger_for(stage, effect, &replies);
            }
        }
        Ok(j.undefined())
    }

    /// Whether callbacks of the current policy still run.
    fn asks(&self) -> JsResult<J, bool> {
        let j = self.js;
        let port = self.opt("policy", "port")?;
        if j.is_undefined(&port) {
            return Ok(false);
        }
        let chain = j.call_static(&port, "close", &[self.field("runSignal", "reason")?])?;
        Ok(!j.is_undefined(&chain))
    }

    /// A compaction bounds its own cleanup.
    fn outlast(&self, replies: &J::Value) -> JsResult<J> {
        let open = self.open_work(replies)?;
        if open.is_empty() {
            return Ok(self.js.undefined());
        }
        let open = self.js.array(&open)?;
        self.js
            .call_static(&self.js.global_value("Promise")?, "allSettled", &[open])
    }

    pub(super) fn linger_for(&self, stage: &'static str, effect: J::Value, replies: &J::Value) -> JsResult<J> {
        let j = self.js;
        let mut open = self.open_work(replies)?;
        let port = self.opt("policy", "port")?;
        if stage == AUTHORIZATION && !j.is_undefined(&port) {
            // The chain of the callbacks runs on to its end.
            let chain = j.call_static(&port, "close", &[self.field("runSignal", "reason")?])?;
            open.push(chain);
        }
        if open.is_empty() {
            return Ok(j.undefined());
        }
        let done = j.call_static(&j.global_value("Promise")?, "allSettled", &[j.array(&open)?])?;
        let settled = self.host("settlesWithin", &[done.clone(), self.teardown()?])?;
        self.child(&[("stage", j.string(stage)), ("effect", effect), ("done", done)])?
            .resume(settled, Self::lingered)
    }

    /// The callbacks that still run, and the slots that wait for them.
    fn open_work(&self, replies: &J::Value) -> JsResult<J, Vec<J::Value>> {
        let j = self.js;
        let [bodies, started] = j.read_slots(&self.get("leases")?, ["inFlightTools", "started"])?;
        let started = j.call_static(&started, "values", &[])?;
        let from = |source| j.elements(&j.call_static(&j.global_value("Array")?, "from", &[source])?);
        let work = [j.elements(replies)?, from(bodies)?, from(started)?].concat();
        let promise = j.global_value("Promise")?;
        let mut open = Vec::new();
        for value in work {
            if j.is_instance(&value, &promise)? {
                open.push(value);
            }
        }
        Ok(open)
    }

    fn lingered(&self, [settled, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let programs = self.field("leases", "programs")?;
        if j.truthy(&settled) || j.is_undefined(&programs) {
            return self.waited([settled, j.undefined(), j.undefined(), j.undefined()]);
        }
        // A nested call that ignores the abort runs out of time together with its program.
        // Its own error comes first.
        let last = self.host("settlesWithin", &[self.get("done")?, j.number(1.)])?;
        self.resume(last, Self::waited)
    }

    /// Find the first call whose body still runs. Its name goes into the error.
    fn find_deaf(&self) -> JsResult<J> {
        let j = self.js;
        let started = j.call_static(&self.field("leases", "started")?, "entries", &[])?;
        let rows = j.elements(&j.call_static(&j.global_value("Array")?, "from", &[started])?)?;
        let promise = j.global_value("Promise")?;
        let mut open = Vec::new();
        for row in rows {
            if j.is_instance(&j.get_static(&row, "1")?, &promise)? {
                open.push(row);
            }
        }
        self.child(&[("rows", j.array(&open)?)])?
            .next_deaf(std::array::from_fn(|_| j.boolean(true)))
    }

    /// `settled` tells about the call before the first row.
    fn next_deaf(&self, [settled, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        if !j.truthy(&settled) {
            j.write_slot(&self.get("marks")?, "deafSlot", &self.get("slot")?)?;
            return self.ignored([j.string(EXECUTION), self.get("slot")?, j.undefined(), j.undefined()]);
        }
        let row = j.call_static(&self.get("rows")?, "shift", &[])?;
        if j.is_undefined(&row) {
            return self.ignored([self.get("stage")?, j.undefined(), j.undefined(), j.undefined()]);
        }
        self.put("slot", &j.get_static(&row, "0")?)?;
        let settled = self.host("settlesNow", &[j.get_static(&row, "1")?])?;
        self.resume(settled, Self::next_deaf)
    }

    fn ignored(&self, [stage, slot, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let name = if j.is_undefined(&slot) {
            self.open_tool()?
        } else {
            j.call_static(&self.field("leases", "names")?, "get", &[slot])?
        };
        // Nobody waits for the deaf callback again when the run closes.
        j.call_static(&self.field("leases", "inFlightTools")?, "clear", &[])?;
        j.call_static(&self.field("leases", "started")?, "clear", &[])?;
        let reason = self.field("runSignal", "reason")?;
        Err(j.throw(self.host("stageTeardown", &[self.teardown()?, name, stage, reason])?))
    }

    fn waited(&self, [settled, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        if !j.truthy(&settled) {
            return self.find_deaf();
        }
        let abandoned = self.field("marks", "abandoned")?;
        if !j.is_undefined(&abandoned) {
            // A nested call that its program left ignored the end of the program.
            return Err(j.throw(abandoned));
        }
        self.resume(self.get("done")?, Self::note_throw)
    }

    /// The hooks behind a callback that threw do not start. A question for a permission that threw
    /// counts as an error.
    fn note_throw(&self, [settled, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        for row in j.elements(&settled)? {
            let value = j.get_static(&row, "value")?;
            let review = j.opt_get_static(&value, "review")?;
            let refused = !j.nullish(&review) && tool_flow::refused(j, &review)?;
            if refused || self.broker_threw(&value)? {
                j.write_slot(&self.get("marks")?, "threw", &j.boolean(true))?;
            }
        }
        Ok(settled)
    }

    /// The chain around a permission settles with everything that it waited for.
    fn broker_threw(&self, chain: &J::Value) -> JsResult<J, bool> {
        let j = self.js;
        if self
            .get("stage")
            .map(|stage| j.text(&stage).as_deref() != Some(AUTHORIZATION))?
            || !j.is_array(chain)?
        {
            return Ok(false);
        }
        for row in j.elements(chain)? {
            let kind = j.opt_get_static(&j.get_static(&row, "value")?, "kind")?;
            if j.text(&kind).as_deref() == Some("failure") {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The name of the call whose callback doesn't end.
    fn open_tool(&self) -> JsResult<J> {
        let j = self.js;
        let [mut slot, slots] = j.read_slots(&self.get("effect")?, ["slot", "slots"])?;
        if !j.is_undefined(&slots) {
            slot = j.get_static(&slots, "0")?;
        }
        let call = j.get_static(&self.get("effect")?, "call")?;
        if !j.is_undefined(&call) {
            return j.get_static(&call, "toolName");
        }
        let names = self.field("leases", "names")?;
        let known = j.call_static(&names, "get", &[slot])?;
        if !j.is_undefined(&known) {
            return Ok(known);
        }
        let all = j.call_static(
            &j.global_value("Array")?,
            "from",
            &[j.call_static(&names, "values", &[])?],
        )?;
        j.call_static(&all, "at", &[j.number(-1.)])
    }
}
