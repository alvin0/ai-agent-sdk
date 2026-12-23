//! The state remains reachable from its owner. Bound continuations retain
//! the exact state being sealed even when reset has already opened another.
use super::{Flow, Js, JsResult};
use crate::run_engine::{idle, release_plan};
use std::slice::from_ref;

impl<J: Js> Flow<J> {
    pub(super) fn lease(&self, op: &str, owner: J::Value, (a, b): (J::Value, J::Value)) -> JsResult<J> {
        let js = self.js;
        let key = from_ref(&owner);
        match op {
            "observe" => self.observe_result(&owner, a, b),
            "idle" => self.lease_idle(&owner, a),
            "running" if js.truthy(&self.map("observerRuns", "has", key)?) => Ok(js.boolean(true)),
            "running" => {
                let state = self.state(&owner)?;
                if js.is_undefined(&state) {
                    return Ok(state);
                }
                Ok(js.boolean(!js.is_undefined(&js.get_static(&state, "active")?)))
            }
            "retained" => self.retained(&owner, &a),
            "detached" => self.detached(&owner, &a),
            "checkpoint" => self.checkpoint(&owner),
            _ => {
                if op == "close" {
                    self.map("closed", "add", key)?;
                }
                self.release_lease(&owner, op, a)
            }
        }
    }
    fn observe_result(&self, owner: &J::Value, observer: J::Value, result: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.is_undefined(&observer) || js.truthy(&self.map("observerRuns", "has", from_ref(owner))?) {
            return Ok(result);
        }
        let clear = self.bind(owner, |f, o, _| {
            f.map("observerRuns", "delete", from_ref(o))?;
            Ok(f.js.undefined())
        })?;
        let pending = js.call_static(&result, "finally", &[clear])?;
        self.map("observerRuns", "set", &[owner.clone(), pending.clone()])?;
        Ok(pending)
    }
    fn lease_idle(&self, owner: &J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let mut done = self.map("observerRuns", "get", from_ref(owner))?;
        if js.nullish(&done) {
            let active = js.opt_get_static(&self.state(owner)?, "active")?;
            done = js.opt_get_static(&active, "done")?;
        }
        let aborted = js.equal(&js.opt_get_static(&signal, "aborted")?, &js.boolean(true));
        match idle([!js.is_undefined(&done), !js.is_undefined(&signal), aborted]) {
            "inactive" => Ok(js.undefined()),
            "reject" => js.call_static(
                &js.global_value("Promise")?,
                "reject",
                &[js.get_static(&signal, "reason")?],
            ),
            _ => self.h(
                "waitForHost",
                &[done, signal, js.undefined(), js.undefined(), js.boolean(true)],
            ),
        }
    }
    fn release_lease(&self, owner: &J::Value, op: &str, reason: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = self.state(owner)?;
        if js.is_undefined(&state) {
            return Ok(state);
        }
        let active = js.get_static(&state, "active")?;
        let closing = js.get_static(&state, "closing")?;
        let route = release_plan([
            op == "cancel",
            op == "reset",
            js.equal(&js.get_static(&state, "sealed")?, &js.boolean(true)),
            !js.is_undefined(&closing),
            !js.is_undefined(&active),
        ]);
        let pair = || js.record_static(&[("state", state.clone()), ("owner", owner.clone())]);
        match route {
            "released" => Ok(js.undefined()),
            "join" => Ok(closing),
            "busy" => Err(js.throw(self.lease_error("reset")?)),
            "cancel" => self.h("abortAndDrain", &[active, reason]),
            "reset" => {
                let ctx = pair()?;
                let pending = self.h("end", &[owner.clone(), state, js.string("reset")])?;
                if js.truthy(&pending) {
                    let seal = self.bind(&ctx, Self::seal)?;
                    js.call_static(&pending, "then", &[seal.clone(), seal])?;
                } else {
                    self.seal(&ctx, &[])?;
                }
                for name in ["states", "historyExposed", "memoryExposed"] {
                    self.map(name, "delete", from_ref(owner))?;
                }
                Ok(js.undefined())
            }
            _ => {
                let pending = if route == "cancelAndClose" {
                    let drain = self.h("abortAndDrain", &[active, self.lease_error("closing")?])?;
                    js.call_static(&drain, "then", &[self.bind(&pair()?, Self::notify_close)?])?
                } else {
                    self.notify_close(&pair()?, &[])?
                };
                if js.truthy(&pending) {
                    js.set_static(&state, "closing", &pending)?;
                }
                Ok(pending)
            }
        }
    }
    fn lease_error(&self, name: &str) -> JsResult<J> {
        self.h("hostError", &[self.js.get(&self.h("sessionDiagnostics", &[])?, name)?])
    }
    fn notify_close(&self, pair: &J::Value, _: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let pending = self.h(
            "end",
            &[
                js.get_static(pair, "owner")?,
                js.get_static(pair, "state")?,
                js.string("close"),
            ],
        )?;
        if js.truthy(&pending) {
            js.call_static(&pending, "finally", &[self.bind(pair, Self::seal)?])
        } else {
            self.seal(pair, &[])
        }
    }
    fn seal(&self, pair: &J::Value, _: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let state = js.get_static(pair, "state")?;
        js.set_static(&state, "sealed", &js.boolean(true))?;
        if js.truthy(&self.field(&js.get_static(pair, "owner")?, "retained")?) {
            let history = js.get_static(&state, "history")?;
            let images = if js.nullish(&history) {
                js.undefined()
            } else {
                js.call_static(&history, "imageRetentionSnapshot", &[])?
            };
            js.set_static(&state, "retainedImages", &images)?;
        }
        self.h("storeCheckpoint", from_ref(&state))?;
        self.h("expireFreeSession", from_ref(&state))?;
        js.opt_call(&js.get_static(&state, "engine")?, "free", &[])?;
        Ok(js.undefined())
    }
    fn checkpoint(&self, owner: &J::Value) -> JsResult<J> {
        let js = self.js;
        let state = self.state(owner)?;
        if js.is_undefined(&state) {
            return Ok(state);
        }
        let checkpoint = self.retained(owner, &state)?;
        if js.is_undefined(&checkpoint) {
            let encoded = js.call_static(&js.get_static(&state, "engine")?, "checkpoint", &[])?;
            return self.decode_checkpoint(owner, &state, encoded);
        }
        crate::js_glue::session_hooks::dispatch(js, &js.array(&[js.string("retainedSnapshot"), state, checkpoint])?)
    }
    pub(super) fn retained(&self, owner: &J::Value, state: &J::Value) -> JsResult<J> {
        let js = self.js;
        let checkpoint = js.get_static(state, "checkpoint")?;
        if js.type_of(&checkpoint) == crate::js_glue::Type::String {
            let value = self.decode_checkpoint(owner, state, checkpoint)?;
            js.set_static(state, "checkpoint", &value)?;
        }
        js.get_static(state, "checkpoint")
    }
    fn decode_checkpoint(&self, owner: &J::Value, state: &J::Value, encoded: J::Value) -> JsResult<J> {
        let js = self.js;
        let contents = js.parse(encoded)?;
        let skills = if js.truthy(&js.get_static(state, "hasSkills")?) {
            js.get_static(owner, "skills")?
        } else {
            js.undefined()
        };
        let activated = if js.is_undefined(&skills) {
            js.undefined()
        } else {
            self.h(
                "sessionActivationSnapshot",
                &[js.record_static(&[
                    ("skillCatalog", skills),
                    ("pendingSkillActivations", js.get_static(state, "pendingSkills")?),
                ])?],
            )?
        };
        let snapshot = js.record_static(&[("activated", js.opt_get_static(&activated, "length")?)])?;
        let layout = self.h("sessionBinding", &[js.record_static(&[("snapshot", snapshot)])?])?;
        let extra = if js.truthy(&js.get_static(&layout, "skills")?) {
            js.record_static(&[("skills", js.record_static(&[("activated", activated)])?)])?
        } else {
            js.undefined()
        };
        self.h(
            "project",
            &[owner.clone(), js.get_static(&layout, "version")?, contents, extra],
        )
    }
    pub(super) fn detached(&self, owner: &J::Value, state: &J::Value) -> JsResult<J> {
        let js = self.js;
        let checkpoint = self.retained(owner, state)?;
        if js.is_undefined(&checkpoint) {
            return Ok(checkpoint);
        }
        let prior = js.get_static(state, "closedMemory")?;
        if !js.nullish(&prior) {
            return Ok(prior);
        }
        let ctor = js.get_static(&self.host, "AgentMemory")?;
        let value = js.invoke(
            &js.get_static(&ctor, "fromSnapshot")?,
            &ctor,
            &[
                js.get_static(&checkpoint, "memory")?,
                js.get_static(&js.get_static(owner, "definition")?, "memory")?,
            ],
        )?;
        js.set_static(state, "closedMemory", &value)?;
        Ok(value)
    }
}
