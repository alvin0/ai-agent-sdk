//! One run owns the leases used by policy, execution, and ordered settlement.
use super::{Args, Js, JsResult, Run};
use crate::js_glue::tool_flow::batch;

impl<J: Js> Run<J> {
    pub(super) fn ensure_batch(&self) -> JsResult<J, ()> {
        if self.js.is_undefined(&self.get("batchTeardown")?) {
            self.put("batchTeardown", &self.teardown()?)?;
        }
        Ok(())
    }
    pub(super) fn drain_tools(&self, _: Args<J>) -> JsResult<J> {
        let j = self.js;
        self.ensure_batch()?;
        batch::drain(j, [self.state.clone(), j.undefined(), j.undefined()])
    }
    pub(super) fn dispose_tools(&self, _: Args<J>) -> JsResult<J> {
        let j = self.js;
        self.ensure_batch()?;
        batch::dispose(j, [self.state.clone(), j.undefined(), j.undefined()])
    }
    fn catch_tool(&self, id: J::Value) -> JsResult<J> {
        let j = self.js;
        let fail = j.entry("run.batch_failure", |js, [state, id, cause]| {
            Run::new(js, state).failed([id, cause, js.undefined(), js.undefined()])
        })?;
        j.bind_private(&fail, &[j.undefined(), self.state.clone(), id])
    }
    pub(super) fn settle(&self, effect: &J::Value, slots: J::Value) -> JsResult<J> {
        let j = self.js;
        self.ensure_batch()?;
        let id = j.get_static(effect, "id")?;
        let cut = j.get_static(effect, "cut")?;
        let join = self.child(&[
            ("id", id.clone()),
            ("slots", slots),
            ("at", j.number(0.)),
            ("results", j.array(&[])?),
            ("owner", self.state.clone()),
            ("ending", cut.clone()),
        ])?;
        let none = std::array::from_fn(|_| j.undefined());
        let reply = if j.truthy(&cut) {
            batch::cut(j, &self.state)?;
            join.resume(self.drain_tools(none)?, Self::join)?
        } else {
            join.join(none)?
        };
        if j.is_instance(&reply, &j.get_static(&j.global()?, "Promise")?)? {
            j.call_static(&reply, "catch", &[self.catch_tool(id)?])
        } else {
            Ok(reply)
        }
    }
    /// Take the results in the order of the calls. The first ones go back while a slower call goes
    /// on, unless the batch ends.
    fn join(&self, _: Args<J>) -> JsResult<J> {
        let j = self.js;
        loop {
            let [slots, at] = j.read_slots(&self.state, ["slots", "at"])?;
            let slot = self.index(&slots, at.clone())?;
            if j.is_undefined(&slot) {
                return self.joined_slots();
            }
            let task = batch::started_slot(j, &self.field("leases", "started")?, &slot)?;
            if j.is_instance(&task, &j.global_value("Promise")?)? {
                return self.join_later(task, &at);
            }
            if self.waits(&task)? {
                return self.joined_slots();
            }
            let done = self.keep(&slot, task)?;
            if j.is_instance(&done, &j.global_value("Promise")?)? {
                return self.resume(done, Self::join);
            }
        }
    }
    fn join_later(&self, task: J::Value, at: &J::Value) -> JsResult<J> {
        let first = self.js.numeric(at) == Some(0.);
        if first || self.js.truthy(&self.get("ending")?) {
            return self.resume(task, Self::took);
        }
        let settled = self.host("settlesNow", std::slice::from_ref(&task))?;
        self.put("task", &task)?;
        self.resume(settled, Self::settled_now)
    }
    fn settled_now(&self, [settled, ..]: Args<J>) -> JsResult<J> {
        if self.js.truthy(&settled) {
            self.resume(self.get("task")?, Self::took)
        } else {
            self.joined_slots()
        }
    }
    fn took(&self, [outcome, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let [slots, at] = j.read_slots(&self.state, ["slots", "at"])?;
        let slot = self.index(&slots, at)?;
        if self.waits(&outcome)? {
            // The error stops the calls behind it once the results in front of it are out.
            j.call_static(&self.field("leases", "started")?, "set", &[slot, outcome])?;
            return self.joined_slots();
        }
        let done = self.keep(&slot, outcome)?;
        self.resume(done, Self::join)
    }
    /// Does this outcome end a batch that has results in front of it?
    fn waits(&self, outcome: &J::Value) -> JsResult<J, bool> {
        let [at, ending] = self.js.read_slots(&self.state, ["at", "ending"])?;
        let first = self.js.numeric(&at) == Some(0.);
        Ok(!first && !self.js.truthy(&ending) && crate::js_glue::tool_flow::fatal(self.js, outcome)?)
    }
    /// Returns a promise when the error of this call stops its siblings.
    fn keep(&self, slot: &J::Value, mut outcome: J::Value) -> JsResult<J> {
        let j = self.js;
        // A result that waited behind a slower call can miss its own time limit.
        if !crate::js_glue::tool_flow::fatal(j, &outcome)? && self.is_late(slot)? {
            outcome = self.timed_out(slot)?;
        }
        j.call_static(&self.field("leases", "started")?, "delete", std::slice::from_ref(slot))?;
        let at = j.numeric(&self.get("at")?).unwrap_or_default();
        self.put("at", &j.number(at + 1.))?;
        if crate::js_glue::tool_flow::fatal(j, &outcome)? {
            self.put("ending", &j.boolean(true))?;
        }
        batch::publish(j, [self.state.clone(), slot.clone(), outcome])
    }
    fn joined_slots(&self) -> JsResult<J> {
        let j = self.js;
        let [id, results] = j.read_slots(&self.state, ["id", "results"])?;
        j.record_static(&[("kind", j.string("toolsSettled")), ("id", id), ("results", results)])
    }
    pub(super) fn tool_wave(&self, effect: &J::Value, run: J::Value, callbacks: (J::Value, J::Value)) -> JsResult<J> {
        let j = self.js;
        self.ensure_batch()?;
        let (accept, hold) = callbacks;
        let [slot, id, kind] = j.read_slots(effect, ["slot", "id", "kind"])?;
        let timer = self.timer(&slot)?;
        if j.is_undefined(&timer) || j.truthy(&j.get_static(effect, "cut")?) {
            let value = j.invoke(&run, &j.undefined(), &[])?;
            return if j.is_instance(&value, &j.get_static(&j.global()?, "Promise")?)? {
                j.call_static(&value, "then", &[accept])
            } else {
                j.invoke(&accept, &j.undefined(), &[value])
            };
        }
        let failed = if j.equal(&kind, &j.string("toolAfter")) {
            self.child(&[("effect", effect.clone())])?.bind(Self::unfinished)?
        } else {
            self.catch_tool(id.clone())?
        };
        let state = j.record_static(&[
            ("owner", self.state.clone()),
            ("slot", slot),
            ("id", id),
            ("kind", kind),
            ("accept", accept),
            ("hold", hold),
            ("failed", failed),
        ])?;
        batch::wave(j, [timer, run, state])
    }
}
