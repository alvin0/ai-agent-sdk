use super::{
    policy, scalar,
    session_config::{hook, set_defined},
    to_host,
};
use crate::js_glue::{
    Js, JsResult, Type,
    callback::callback_with,
    promise::{Scope, promise},
    session::freeze,
    sync_policy::overlay,
};
use serde_json::json;
use std::slice::from_ref;

pub(super) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let binding = js.get(args, "0")?;
    let state = js.record(&[
        ("binding", binding.clone()),
        ("agent", js.get(args, "1")?),
        ("timeout", js.get(args, "2")?),
        ("hooks", js.get(args, "3")?),
    ])?;
    let load = callback_with(js, &state, |js, state, args| {
        execute(
            js,
            state,
            [arg(js, args, 0), js.undefined(), arg(js, args, 1), arg(js, args, 2)],
        )
    })?;
    let commit = callback_with(js, &state, |js, state, args| {
        execute(
            js,
            state,
            [arg(js, args, 0), arg(js, args, 1), arg(js, args, 2), arg(js, args, 3)],
        )
    })?;
    freeze(
        js,
        js.record(&[
            ("bindingId", js.get(&binding, "bindingId")?),
            ("load", load),
            ("commit", commit),
        ])?,
    )
}

fn arg<J: Js>(js: J, args: &[J::Value], index: usize) -> J::Value {
    args.get(index).cloned().unwrap_or_else(|| js.undefined())
}

fn execute<J: Js>(js: J, config: J::Value, [conversation, input, signal, logger]: [J::Value; 4]) -> JsResult<J> {
    promise(js, |scope| async move {
        let binding = js.get(&config, "binding")?;
        let hooks = js.get(&config, "hooks")?;
        let commit = !js.is_undefined(&input);
        let action = if commit { "commit" } else { "load" };
        let operation = hook(
            js,
            &hooks,
            "beginCoreCapabilityOperation",
            &[logger.clone(), js.string("core-memory-store"), js.string(action)],
        )?;
        let fields = freeze(
            js,
            js.record(&[
                ("memoryStoreId", js.get(&js.get(&binding, "store")?, "id")?),
                ("memoryBindingId", js.get(&binding, "bindingId")?),
                ("action", js.string(action)),
            ])?,
        )?;
        let job = Job {
            js,
            action,
            data: js.record(&[
                ("config", config),
                ("conversation", conversation),
                ("input", input),
                ("signal", signal.clone()),
                ("operationSignal", signal),
                ("logger", logger),
                ("operation", operation),
                ("fields", fields),
                ("dispatched", js.boolean(false)),
            ])?,
        };
        let result = job.perform(&scope, commit).await;
        js.clear_timer(job.get("timer")?)?;
        result
    })
}

struct Job<J: Js> {
    js: J,
    action: &'static str,
    data: J::Value,
}

impl<J: Js> Job<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.data, key)
    }

    fn set(&self, key: &str, value: &J::Value) -> JsResult<J, ()> {
        self.js.set(&self.data, key, value)
    }

    fn config(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.get("config")?, key)
    }

    fn hook(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        hook(self.js, &self.config("hooks")?, key, args)
    }

    fn log(&self, level: &str, stage: &str, fields: J::Value) -> JsResult<J> {
        let js = self.js;
        js.call(
            &self.get("logger")?,
            level,
            &[js.string(&format!("Memory {} {stage}", self.action)), fields],
        )
    }

    fn aborted(&self, signal: &str) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.js.get(&self.get(signal)?, "aborted")?))
    }

    async fn perform(&self, scope: &Scope<J>, commit: bool) -> JsResult<J> {
        let js = self.js;
        let action = self.action;
        let callback = callback_with(js, &self.data, move |js, data, args| {
            let job = Job { js, action, data };
            let payload = arg(js, args, 0);
            let name = js.text(&js.get(&payload, "0")?).unwrap_or_default();
            job.effect(&name, js.get(&payload, "1")?)
        })?;
        let required = js.equal(
            &js.get(&self.config("binding")?, "requirement")?,
            &js.string("required"),
        );
        let facts = js.record(&[("commit", js.boolean(commit)), ("required", js.boolean(required))])?;
        let result = scope
            .wait_result(self.hook(
                "compositionTask",
                &[
                    js.string("memoryPersistence"),
                    facts,
                    js.string("composition"),
                    callback,
                ],
            ))
            .await;
        match result {
            Ok(facts) => self.outcome(facts),
            Err(error) => self.error(error),
        }
    }

    fn outcome(&self, facts: J::Value) -> JsResult<J> {
        let js = self.js;
        let failure = self.get("failure")?;
        if !js.is_undefined(&failure) {
            return freeze(js, js.record(&[("status", js.string("disabled")), ("error", failure)])?);
        }
        let result = overlay(js, facts)?;
        set_defined(js, &result, "snapshot", self.get("snapshot")?)?;
        freeze(js, result)
    }

    fn error(&self, error: J::Error) -> JsResult<J> {
        let js = self.js;
        let error = js.caught(error)?;
        let failure = self.get("failure")?;
        if !js.is_undefined(&failure) && js.type_of(&error) == Type::Object && js.has(&error, "aborted")? {
            return Err(js.throw(failure));
        }
        Err(js.throw(error))
    }

    fn effect(self, name: &str, input: J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "begin" => {
                if self.aborted("signal")? {
                    return Ok(js.boolean(true));
                }
                self.facts(|| self.begin(), false)
            }
            "invoke" => promise(js, |scope| async move { self.invoke(&scope).await }),
            "succeeded" => self.facts(|| self.success(input), true),
            "failureFacts" => js.record(&[
                ("caller", js.boolean(self.aborted("signal")?)),
                ("operation", js.boolean(self.aborted("operationSignal")?)),
                ("dispatched", self.get("dispatched")?),
            ]),
            "failure" => self.failure(&input),
            _ => Err(js.error("Error", "Unknown memory persistence effect")),
        }
    }

    fn facts(&self, run: impl FnOnce() -> JsResult<J, ()>, success: bool) -> JsResult<J> {
        let js = self.js;
        match run() {
            Ok(()) => Ok(js.boolean(success)),
            Err(error) => {
                js.caught(error)?;
                Ok(js.boolean(!success))
            }
        }
    }

    fn begin(&self) -> JsResult<J, ()> {
        let js = self.js;
        let controller = js.new_instance("AbortController", &[])?;
        let timeout = self.config("timeout")?;
        if !js.is_undefined(&timeout) {
            let callback = callback_with(js, &controller, |js, controller, _| {
                let reason = js.new_instance("Error", &[js.string("Memory callback deadline exceeded")])?;
                js.call(&controller, "abort", &[reason])
            })?;
            let timer = js.global_call("setTimeout", &[callback, timeout])?;
            self.set("timer", &timer)?;
        }
        let signal = js.combine_abort_signals(&[self.get("signal")?, js.get(&controller, "signal")?])?;
        self.set("operationSignal", &signal)?;
        self.log("info", "started", self.get("fields")?)?;
        Ok(())
    }

    fn success(&self, status: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let fields = self.get("fields")?;
        let fields = if self.action == "load" {
            let copy = overlay(js, fields)?;
            js.set(&copy, "outcome", &status)?;
            copy
        } else {
            fields
        };
        self.log("info", "completed", fields)?;
        js.call(&self.get("operation")?, "success", &[])?;
        Ok(())
    }

    fn failure(&self, raw: &J::Value) -> JsResult<J> {
        let js = self.js;
        let code = js.get(raw, "code")?;
        let ctor = js.get(&self.config("hooks")?, "AgentSdkError")?;
        let failure = js.construct(&ctor, &[js.get(raw, "message")?, code.clone()])?;
        self.set("failure", &failure)?;
        let operation = self.get("operation")?;
        if js.truthy(&js.get(raw, "aborted")?) {
            js.call(&operation, "abort", &[])?;
        } else {
            js.call(&operation, "fail", &[failure])?;
        }
        let fields = overlay(js, self.get("fields")?)?;
        js.set(&fields, "code", &code)?;
        self.log("error", "failed", fields)
    }

    async fn invoke(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        let action = self.action;
        let run = async {
            let callback = callback_with(js, &self.data, move |js, data, _| Job { js, data, action }.dispatch())?;
            let signal = self.get("operationSignal")?;
            let name = js.string(&format!("memory.{action}"));
            let value = scope
                .wait_result(self.hook("callRustHost", &[name, callback, signal.clone()]))
                .await?;
            self.read_result(value, &signal)
        };
        match run.await {
            Ok(value) => Ok(value),
            Err(error) => {
                js.caught(error)?;
                js.record(&[("failed", js.boolean(true))])
            }
        }
    }

    fn dispatch(&self) -> JsResult<J> {
        let js = self.js;
        let signal = self.get("operationSignal")?;
        js.call(&signal, "throwIfAborted", &[])?;
        self.set("dispatched", &js.boolean(true))?;
        let binding = self.config("binding")?;
        let key = self.hook(
            "memoryStoreKey",
            &[binding.clone(), self.config("agent")?, self.get("conversation")?],
        )?;
        let store = js.get(&binding, "store")?;
        let options = js.record(&[("signal", signal), ("logger", self.get("logger")?)])?;
        if self.action == "load" {
            return js.call(&store, "load", &[key, options]);
        }
        let input = js.record(&[("key", key)])?;
        js.spread(&input, self.get("input")?)?;
        js.call(&store, "commit", &[freeze(js, input)?, options])
    }

    fn read_result(&self, value: J::Value, signal: &J::Value) -> JsResult<J> {
        let js = self.js;
        let load = self.action == "load";
        if load {
            js.call(signal, "throwIfAborted", &[])?;
            if js.is_undefined(&value) {
                return js.record(&[("revision", js.null())]);
            }
        }
        let source = self.hook("objectValue", &[value])?;
        let revision = policy(js, "memoryRevision", &json!(self.action), |kind, _| {
            if kind == "keys" {
                let keys = js.call(&js.global_value("Reflect")?, "ownKeys", from_ref(&source))?;
                return js.elements(&keys)?.into_iter().map(|value| scalar(js, value)).collect();
            }
            let value = self.hook("ownData", &[source.clone(), js.string("revision")])?;
            scalar(js, value)
        })?;
        if load {
            let input = self.hook("ownData", &[source, js.string("snapshot")])?;
            let ctor = js.get(&self.config("hooks")?, "AgentMemory")?;
            let memory = js.call(&ctor, "fromSnapshot", &[input])?;
            self.set("snapshot", &js.call(&memory, "snapshot", &[])?)?;
        }
        js.record(&[("revision", to_host(js, &revision)?)])
    }
}
