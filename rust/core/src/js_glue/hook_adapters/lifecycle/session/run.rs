use super::{Hooks, Js, JsResult, Session};
use crate::js_glue::{callback::bind_callback, promise::promise};

impl<J: Js> Session<J> {
    pub(super) fn begin(&self, binding: J::Value, task: J::Value, initial: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let state = js.record(&[("binding", binding), ("task", task), ("initial", initial)])?;
        let fields = [
            "ready",
            "checkAbort",
            "assertOpen",
            "first",
            "track",
            "start",
            "assertRunning",
            "hasSystem",
            "systemLoaded",
            "switch",
            "hasOverlay",
            "overlayLoaded",
            "isWorker",
            "workerStart",
            "stop",
        ];
        let host = self.clone();
        let effects = self
            .hooks
            .effects((host, state), &fields, |_, (host, state), name, raw| {
                host.begin_effect(&state, name, raw)
            })?;
        self.hooks.task("hookLifecycleBegin", js.object()?, effects)
    }

    fn begin_effect(&self, state: &J::Value, name: &str, raw: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let session = js.get(state, "session")?;
        let hooks = Hooks {
            scope: js.get(state, "scope")?,
            ..self.hooks.clone()
        };
        match name {
            "ready" => self.ready(state.clone()),
            "checkAbort" => js.call(&js.get(&hooks.scope, "signal")?, "throwIfAborted", &[]),
            "assertOpen" => self.assert_open(),
            "first" => Ok(js.boolean(js.is_undefined(&self.get("identity")?))),
            "track" => self.track(&hooks.scope, session),
            "start" => hooks.emit(
                "SessionStart",
                js.record(&[("source", js.get(&self.get("owner")?, "source")?)])?,
            ),
            "assertRunning" => hooks.assert_running(),
            "hasSystem" => Ok(js.boolean(js.truthy(&js.call(&session, "systemInstructions", &[])?))),
            "systemLoaded" => hooks.instructions(js.get(&js.get(&session, "definition")?, "id")?, "session-start"),
            "switch" => hooks.model_switch(self.get("owner")?, js.get(state, "binding")?, js.get(state, "initial")?),
            "hasOverlay" => Ok(js.boolean(js.truthy(&js.get(&session, "activeAdditionalInstructions")?))),
            "overlayLoaded" => hooks.instructions(js.string("invocation-instructions"), "lazy"),
            "isWorker" => Ok(js.boolean(!js.is_undefined(&js.get(&js.get(&hooks.scope, "identity")?, "agentId")?))),
            "workerStart" => self.worker_start(&hooks, &session, js.get(state, "task")?),
            _ => hooks.stopped(raw),
        }
    }

    fn ready(&self, state: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let host = self.clone();
        promise(js, |job| async move {
            job.wait_result(host.get("ending")).await?;
            let scope = host.scope()?;
            let session = host.deref()?;
            if js.is_undefined(&scope) || js.is_undefined(&session) {
                return Ok(js.boolean(false));
            }
            js.set(&state, "scope", &scope)?;
            js.set(&state, "session", &session)?;
            Ok(js.boolean(true))
        })
    }

    fn track(&self, scope: &J::Value, session: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let identity = js.object()?;
        js.copy_except(&identity, &js.get(scope, "identity")?, &["runId"])?;
        self.set("identity", identity)?;
        js.opt_call(&self.get("tracker")?, "add", &[session, self.get("reference")?])?;
        Ok(js.undefined())
    }

    fn worker_start(&self, hooks: &Hooks<J>, session: &J::Value, task: J::Value) -> JsResult<J> {
        let js = hooks.js;
        let identity = js.get(&hooks.scope, "identity")?;
        let id = js.get(&identity, "agentId")?;
        let kind = js.get(&identity, "agentType")?;
        let actual = if js.nullish(&task) {
            js.opt_get(&js.get(&js.get(session, "options")?, "team")?, "lifecycleTask")?
        } else {
            task
        };
        let payload = js.record(&[("agentId", id)])?;
        set_defined(js, &payload, "agentType", kind)?;
        set_defined(js, &payload, "task", actual)?;
        hooks.fire_decision("SubagentStart", payload, js.undefined())
    }

    pub(super) fn skills(&self) -> JsResult<J> {
        let js = self.hooks.js;
        let hooks = Hooks {
            scope: self.scope()?,
            ..self.hooks.clone()
        };
        let effects = hooks.effects(
            self.clone(),
            &["list", "claim", "emit", "assertRunning"],
            |hooks, host, name, raw| match name {
                "list" => host.skill_rows(hooks),
                "claim" => {
                    let reported = host.get("reported")?;
                    if hooks
                        .js
                        .truthy(&hooks.js.call(&reported, "has", std::slice::from_ref(&raw))?)
                    {
                        return Ok(hooks.js.boolean(false));
                    }
                    hooks.js.call(&reported, "add", &[raw])?;
                    Ok(hooks.js.boolean(true))
                }
                "emit" => hooks.emit("InstructionsLoaded", raw),
                _ => hooks.assert_running(),
            },
        )?;
        hooks.task("hookLifecycleSkills", js.object()?, effects)
    }

    fn skill_rows(&self, hooks: &Hooks<J>) -> JsResult<J> {
        let js = hooks.js;
        if js.is_undefined(&hooks.scope) {
            return js.array(&[]);
        }
        let rows = js.opt_call(&js.opt_get(&self.deref()?, "skills")?, "activatedSummaries", &[])?;
        if js.nullish(&rows) {
            return js.array(&[]);
        }
        let map = js.function(move |[row, _, _]| {
            js.record(&[("id", js.get(&row, "id")?), ("source", js.get(&row, "source")?)])
        })?;
        js.call(&rows, "map", &[map])
    }

    pub(super) fn finish(&self, threw: J::Value, failed: J::Value, one_shot: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let input = js.record(&[("threw", threw), ("failed", failed), ("oneShot", one_shot)])?;
        let effects = self.hooks.effects(
            (self.clone(), self.scope()?),
            &["available", "finishWorker", "end"],
            |hooks, (host, scope), name, raw| match name {
                "available" => Ok(hooks.js.boolean(!hooks.js.is_undefined(&scope))),
                "finishWorker" => hooks.api("finishWorkerLifecycle", &[scope, hooks.js.string("")]),
                _ => host.end(raw, scope),
            },
        )?;
        self.hooks.task("hookLifecycleFinish", input, effects)
    }

    pub(super) fn task(&self, action: J::Value, task: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let state = js.record(&[("task", task), ("signal", signal)])?;
        let effects = self.hooks.effects(
            (self.clone(), state),
            &["available", "emit", "assertRunning", "block"],
            |_, (host, state), name, raw| host.task_effect(&state, name, raw),
        )?;
        self.hooks
            .task("hookLifecycleTask", js.record(&[("action", action)])?, effects)
    }

    fn task_effect(&self, state: &J::Value, name: &str, raw: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        match name {
            "available" => {
                let mut scope = self.scope()?;
                if js.nullish(&scope) {
                    scope = self.create_scope(js.get(state, "signal")?, self.event_emitter()?, js.undefined())?;
                }
                js.set(state, "scope", &scope)?;
                Ok(js.boolean(!js.is_undefined(&scope)))
            }
            "emit" => self.emit_task(state, &raw),
            "assertRunning" => js.call(&js.get(state, "scope")?, "assertRunning", &[]),
            _ => super::super::error_code(js, "LIFECYCLE_TASK_BLOCKED", raw),
        }
    }

    fn emit_task(&self, state: &J::Value, raw: &J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let task = js.get(state, "task")?;
        let payload = js.record(&[("taskId", js.get(&task, "id")?), ("subject", js.get(&task, "title")?)])?;
        if !js.is_undefined(&js.get(&task, "owner")?) {
            js.define(&payload, "assignee", &js.get(&task, "owner")?)?;
        }
        let event = js.text(raw).unwrap_or_default();
        if event == "TaskCreated" {
            js.define(&payload, "description", &js.get(&task, "notes")?)?;
        }
        let hooks = Hooks {
            scope: js.get(state, "scope")?,
            ..self.hooks.clone()
        };
        hooks.fire_decision(&event, payload, js.get(state, "signal")?)
    }

    fn event_emitter(&self) -> JsResult<J> {
        let js = self.hooks.js;
        bind_callback(js, &self.get("reference")?, move |[reference, event, _]| {
            let data = js.record(&[("reference", reference), ("event", event)])?;
            let observe = bind_callback(js, &data, move |[data, _, _]| {
                let session = js.call(&js.get(&data, "reference")?, "deref", &[])?;
                js.opt_call(&js.opt_get(&session, "options")?, "onEvent", &[js.get(&data, "event")?])
            })?;
            let promise = js.call(&js.global_value("Promise")?, "resolve", &[])?;
            let delivery = js.call(&promise, "then", &[observe])?;
            js.call(&delivery, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
            Ok(js.undefined())
        })
    }
}

fn set_defined<J: Js>(js: J, output: &J::Value, key: &str, value: J::Value) -> JsResult<J, ()> {
    if !js.is_undefined(&value) {
        js.define(output, key, &value)?;
    }
    Ok(())
}
