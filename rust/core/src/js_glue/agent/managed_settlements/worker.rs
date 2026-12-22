use super::{Js, JsResult, Settlements, promise};
use crate::js_glue::{Type, promise::Deferred};

impl<J: Js> Settlements<J> {
    pub(super) fn find_member(&self, name: &J::Value) -> JsResult<J> {
        let js = self.js;
        for member in js.elements(&self.team_call("members", &[])?)? {
            if js.equal(&js.get(&member, "name")?, name) {
                return Ok(member);
            }
        }
        Ok(js.undefined())
    }

    pub(super) fn on_event(&self, event: J::Value) -> JsResult<J> {
        let js = self.js;
        let kind = js.get(&event, "type")?;
        if !js.text(&kind).is_some_and(|kind| kind.starts_with("member-run-")) || !js.has(&event, "member")? {
            return Ok(js.undefined());
        }
        let name = js.get(&event, "member")?;
        if js.type_of(&name) != Type::String {
            return Ok(js.undefined());
        }
        let worker = js.call(&self.host("workers")?, "get", &[name])?;
        let state = self.clone();
        let effect = js.function5(move |[event, worker, operation, payload, _]| {
            state.event_effect([event, worker, operation, payload])
        })?;
        let effect = js.bind_private(&effect, &[js.undefined(), event, worker])?;
        self.helper("agentPolicy", &[js.string("teamManagedSettlementEvent"), kind, effect])?;
        Ok(js.undefined())
    }

    fn event_effect(&self, [event, worker, operation, payload]: [J::Value; 4]) -> JsResult<J> {
        let js = self.js;
        match js.text(&operation).as_deref() {
            Some("lead") => self.record_lead(&event, payload)?,
            Some("worker") => {
                return Ok(js.boolean(!js.is_undefined(&worker) && !js.truthy(&js.get(&worker, "closing")?)));
            }
            Some("settled") => return js.get(&worker, "settledComplete"),
            Some("start") => self.start_followup(&worker)?,
            Some("finish") => self.finish_followup(worker)?,
            _ => {}
        }
        Ok(js.undefined())
    }

    fn record_lead(&self, event: &J::Value, payload: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if !js.equal(&js.get(event, "member")?, &self.host("leadName")?) {
            return Ok(());
        }
        let kind = js.get(event, "type")?;
        if matches!(js.text(&kind).as_deref(), Some("member-run-end" | "member-run-error")) {
            self.set("latestResponse", &js.get(event, "response")?)?;
            let failure = if js.truthy(&payload) {
                js.get(event, "error")?
            } else {
                js.undefined()
            };
            self.set("leadFailure", &failure)?;
        }
        Ok(())
    }

    fn start_followup(&self, worker: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        js.set(worker, "status", &js.string("running"))?;
        js.set(worker, "settledComplete", &js.boolean(false))?;
        js.set(worker, "result", &js.undefined())?;
        js.set(worker, "error", &js.undefined())?;
        let Deferred { promise, resolve, .. } = Deferred::new(js)?;
        js.set(worker, "settled", &promise)?;
        let evidence = js.get(&self.hooks, "recordEvidence")?;
        let mark = js.function(move |[worker, resolve, _]| {
            js.invoke(&evidence, &js.undefined(), std::slice::from_ref(&worker))?;
            js.set(&worker, "settledComplete", &js.boolean(true))?;
            js.invoke(&resolve, &js.undefined(), &[])
        })?;
        let mark = js.bind_private(&mark, &[js.undefined(), worker.clone(), resolve])?;
        js.set(worker, "markSettled", &mark)
    }

    fn finish_followup(&self, worker: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let state = self.clone();
        let current = worker.clone();
        let task = promise(js, |scope| async move {
            if js.truthy(&js.get(&current, "closing")?) {
                return Ok(js.undefined());
            }
            let member = state.find_member(&state.worker_name(&current)?)?;
            let outcome = js.opt_get(&member, "outcome")?;
            state.record_outcome(&current, &outcome)?;
            let args = [state.worker_name(&current)?, state.host("signal")?];
            scope.wait_result(state.team_call("whenIdle", &args)).await?;
            scope.wait_result(state.notify(current.clone())).await?;
            js.call(&current, "markSettled", &[])?;
            scope
                .wait_result(state.host_call("releaseDependents", &[current]))
                .await?;
            Ok(js.undefined())
        })?;
        let settle = js.function(move |[worker, _, _]| {
            js.call(&worker, "markSettled", &[])?;
            Ok(js.undefined())
        })?;
        let settle = js.bind_private(&settle, &[js.undefined(), worker])?;
        js.call(&task, "catch", &[settle])?;
        Ok(())
    }

    fn record_outcome(&self, worker: &J::Value, outcome: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let complete = js.equal(&js.opt_get(outcome, "kind")?, &js.string("completed"));
        js.set(
            worker,
            "status",
            &js.string(if complete { "completed" } else { "failed" }),
        )?;
        let error = if js.equal(&js.opt_get(outcome, "kind")?, &js.string("failed")) {
            js.get(outcome, "message")?
        } else {
            js.undefined()
        };
        js.set(worker, "error", &error)?;
        if !js.is_undefined(&js.opt_get(outcome, "text")?) {
            let result = js.record(&[
                ("worker", self.worker_name(worker)?),
                (
                    "agentId",
                    js.get(&js.get(&js.get(worker, "session")?, "definition")?, "id")?,
                ),
                ("conversationId", js.get(&js.get(worker, "session")?, "conversationId")?),
                ("text", js.get(outcome, "text")?),
                (
                    "succeeded",
                    js.boolean(js.equal(&js.get(outcome, "kind")?, &js.string("completed"))),
                ),
            ])?;
            if !js.is_undefined(&js.get(outcome, "structured")?) {
                js.define(&result, "structured", &js.get(outcome, "structured")?)?;
            }
            let frozen = js.call(&js.global_value("Object")?, "freeze", &[result])?;
            js.set(worker, "result", &frozen)?;
        }
        Ok(())
    }
}
