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
        let results = j.array(&[])?;
        let owner = j.record_static(&[("owner", self.state.clone()), ("results", results.clone())])?;
        let reply = self.host(
            "joinHost",
            &[
                slots,
                self.field("leases", "started")?,
                owner,
                j.entry("tool-take-slot", batch::take_slot)?,
                j.entry("tool-publish", batch::publish)?,
                j.record_static(&[
                    ("kind", j.string("toolsSettled")),
                    ("id", id.clone()),
                    ("results", results),
                ])?,
            ],
        )?;
        if j.is_instance(&reply, &j.get_static(&j.global()?, "Promise")?)? {
            j.call_static(&reply, "catch", &[self.catch_tool(id)?])
        } else {
            Ok(reply)
        }
    }
    pub(super) fn tool_wave(&self, effect: &J::Value, run: J::Value, callbacks: (J::Value, J::Value)) -> JsResult<J> {
        let j = self.js;
        self.ensure_batch()?;
        let (accept, hold) = callbacks;
        let [slot, id, kind] = j.read_slots(effect, ["slot", "id", "kind"])?;
        let timer = self.timer(&slot)?;
        if j.is_undefined(&timer) {
            let value = j.invoke(&run, &j.undefined(), &[])?;
            return if j.is_instance(&value, &j.get_static(&j.global()?, "Promise")?)? {
                j.call_static(&value, "then", &[accept])
            } else {
                j.invoke(&accept, &j.undefined(), &[value])
            };
        }
        let state = j.record_static(&[
            ("owner", self.state.clone()),
            ("slot", slot),
            ("id", id.clone()),
            ("kind", kind),
            ("accept", accept),
            ("hold", hold),
            ("failed", self.catch_tool(id)?),
        ])?;
        batch::wave(j, [timer, run, state])
    }
}
