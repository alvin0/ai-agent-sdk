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
            "running" => self.running(&owner),
            "retained" => self.retained(&owner, &a),
            "detached" => self.detached(&owner, &a),
            "checkpoint" => self.checkpoint(&owner),
            _ => {
                let running = js.truthy(&self.running(&owner)?);
                if op == "close" && !running {
                    self.map("closed", "add", key)?;
                }
                self.release_lease(&owner, (op, running), a)
            }
        }
    }
    pub(super) fn running(&self, owner: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.truthy(&self.map("observerRuns", "has", from_ref(owner))?) {
            return Ok(js.boolean(true));
        }
        let state = self.state(owner)?;
        if js.is_undefined(&state) {
            return Ok(state);
        }
        Ok(js.boolean(!js.is_undefined(&js.get_static(&state, "active")?)))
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
    pub(super) fn release_lease(&self, owner: &J::Value, (op, running): (&str, bool), reason: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = self.state(owner)?;
        if js.is_undefined(&state) {
            return Ok(state);
        }
        let [active, closing, sealed] = js.read_slots(&state, ["active", "closing", "sealed"])?;
        let route = release_plan([
            op == "cancel",
            op == "reset",
            js.equal(&sealed, &js.boolean(true)),
            !js.is_undefined(&closing),
            // The end of a run is still announced after its last effect. There is nothing left to cancel then.
            if op == "cancel" {
                !js.is_undefined(&active)
            } else {
                running
            },
        ]);
        let pair = || js.record_static(&[("state", state.clone()), ("owner", owner.clone())]);
        match route {
            "released" => Ok(js.undefined()),
            "join" => Ok(closing),
            "busy" if op == "reset" => Err(js.throw(self.lease_error(op)?)),
            "busy" => js.call_static(&js.global_value("Promise")?, "reject", &[self.lease_error(op)?]),
            "cancel" => self.h("abortAndDrain", &[active, reason]),
            "reset" => {
                self.reset_lease(owner, (&state, &pair()?))?;
                Ok(js.undefined())
            }
            _ => {
                let close = pair()?;
                crate::js_glue::engine_handles::mark_close(js, &close)?;
                let pending = self.notify_close(&close)?;
                if js.truthy(&pending) {
                    js.set_static(&state, "closing", &pending)?;
                }
                Ok(pending)
            }
        }
    }
    fn reset_lease(&self, owner: &J::Value, (state, ctx): (&J::Value, &J::Value)) -> JsResult<J, ()> {
        let js = self.js;
        let pending = self.h("end", &[owner.clone(), state.clone(), js.string("reset")])?;
        // The next lead of a team uses the same port, so this one ends at once.
        let shared = self.flag(state, "team")?;
        if shared || !js.truthy(&pending) {
            self.seal(ctx, &[])?;
        }
        if js.truthy(&pending) {
            let ended = if shared {
                js.get_static(&self.host, "ignore")?
            } else {
                self.bind(ctx, Self::seal)?
            };
            js.call_static(&pending, "then", &[ended.clone(), ended])?;
        }
        for name in ["states", "historyExposed", "memoryExposed"] {
            self.map(name, "delete", from_ref(owner))?;
        }
        Ok(())
    }
    fn lease_error(&self, name: &str) -> JsResult<J> {
        self.h("hostError", &[self.js.get(&self.h("sessionDiagnostics", &[])?, name)?])
    }
    fn notify_close(&self, pair: &J::Value) -> JsResult<J> {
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
        let engine = js.get_static(&state, "engine")?;
        crate::js_glue::engine_handles::end_lead(js, &engine, pair)?;
        crate::js_glue::engine_handles::release(js, &engine)?;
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
            self.reach_history(&state)?;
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
        let history = js.get_static(state, "history")?;
        if js.truthy(&history) && js.truthy(&self.h("callerJournal", from_ref(&history))?) {
            js.set_static(&contents, "history", &js.call_static(&history, "snapshot", &[])?)?;
        }
        let memory = js.get_static(state, "memory")?;
        if js.truthy(&memory) && js.truthy(&self.h("callerMemory", from_ref(&memory))?) {
            js.set_static(&contents, "memory", &js.call_static(&memory, "snapshot", &[])?)?;
        }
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
        let extra = js.object()?;
        let binding = js.get_static(state, "memoryBindingId")?;
        if !js.is_undefined(&binding) {
            js.set_static(&extra, "memoryBindingId", &binding)?;
        }
        if js.truthy(&js.get_static(&layout, "skills")?) {
            js.set_static(&extra, "skills", &js.record_static(&[("activated", activated)])?)?;
        }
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
