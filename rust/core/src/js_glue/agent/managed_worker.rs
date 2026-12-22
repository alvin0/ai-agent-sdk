mod follow;

use super::{Js, JsResult};
use crate::js_glue::{
    Type,
    promise::{Scope, promise},
    team_signals::{abortable, combine, optional_deadline},
};

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let command = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let instance = js.get(&args, "1")?;
    let runtime = js.get(&args, "2")?;
    if command == "init" {
        js.set(&instance, "host", &runtime)?;
        return Ok(js.undefined());
    }
    let worker = Worker {
        js,
        instance,
        runtime,
        hooks,
    };
    let input = js.get(&args, "3")?;
    match command.as_str() {
        "beginWorker" => worker.begin(),
        "startWorker" => promise(js, |scope| async move {
            let started = worker.start(input)?;
            scope.wait_result(Ok(started)).await
        }),
        "runInput" => worker.run_input(input),
        "followWorker" => worker.follow(input),
        _ => Err(js.error("TypeError", "Unknown managed worker command")),
    }
}

#[derive(Clone)]
struct Worker<J: Js> {
    js: J,
    instance: J::Value,
    runtime: J::Value,
    hooks: J::Value,
}

type Effect<J> = fn(&Worker<J>, <J as Js>::Value, <J as Js>::Value) -> JsResult<J>;

impl<J: Js> Worker<J> {
    fn host(&self) -> JsResult<J> {
        self.js.get(&self.instance, "host")
    }

    fn option(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.host()?, key)
    }

    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.runtime, key)
    }

    fn set(&self, key: &str, value: &J::Value) -> JsResult<J, ()> {
        self.js.set(&self.runtime, key, value)
    }

    fn host_call(&self, method: &str, values: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.host()?, method, values)
    }

    fn helper(&self, method: &str, values: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.hooks, method, values)
    }

    fn controller_signal(&self) -> JsResult<J> {
        self.js.get(&self.get("controller")?, "signal")
    }

    fn name(&self) -> JsResult<J> {
        self.js.get(&self.get("request")?, "name")
    }

    fn policy<F>(&self, name: &str, action: F) -> JsResult<J>
    where
        F: Fn(&Self, &str) -> JsResult<J> + 'static,
    {
        let js = self.js;
        let worker = self.clone();
        let callback = js.function(move |[kind, _, _]| action(&worker, &js.text(&kind).unwrap_or_default()))?;
        self.helper("agentPolicy", &[js.string(name), js.null(), callback])
    }

    fn task(&self, operation: &str, context: J::Value, effects: &[(&str, Effect<J>)]) -> JsResult<J> {
        let js = self.js;
        let callbacks = js.object()?;
        for (name, effect) in effects {
            let worker = self.clone();
            let context = context.clone();
            let effect = *effect;
            let callback = js.function(move |[input, _, _]| effect(&worker, context.clone(), input))?;
            js.set(&callbacks, name, &callback)?;
        }
        let worker = self.clone();
        for (name, method, host) in [
            ("notify", "notifyLead", true),
            ("settle", "markSettled", false),
            ("release", "releaseDependents", true),
        ] {
            let worker = worker.clone();
            let callback = js.function(move |_| worker.settlement_step(method, host))?;
            js.set(&callbacks, name, &callback)?;
        }
        let capture = js.function(move |[_, error, _]| {
            js.set(&context, "thrown", &error)?;
            Ok(js.boolean(false))
        })?;
        let options = js.record(&[("captureCallbackError", capture)])?;
        self.helper("managedTask", &[js.string(operation), callbacks, options])
    }

    fn settlement_step(&self, method: &str, host: bool) -> JsResult<J> {
        if host {
            return self.host_call(method, std::slice::from_ref(&self.runtime));
        }
        self.js.call(&self.runtime, method, &[])?;
        Ok(self.js.undefined())
    }

    fn begin(&self) -> JsResult<J> {
        let js = self.js;
        let name = self.name()?;
        self.policy("teamBeginWorker", move |worker, kind| match kind {
            "registered" => {
                let current = js.call(&worker.option("workerRuntimes")?, "get", std::slice::from_ref(&name))?;
                Ok(js.boolean(js.equal(&current, &worker.runtime)))
            }
            "unhold" => {
                worker.unhold()?;
                worker.mark_pending(&name)?;
                Ok(js.undefined())
            }
            "run" => worker.launch(name.clone()),
            fact => worker.fact(fact),
        })?;
        Ok(js.undefined())
    }

    fn fact(&self, fact: &str) -> JsResult<J> {
        let js = self.js;
        match fact {
            "status" | "closing" | "starting" => self.get(fact),
            "owns" => Ok(js.boolean(js.equal(&self.get("inputOwnsSettlement")?, &js.boolean(true)))),
            "aborted" => js.get(&self.option("signal")?, "aborted"),
            "admit" => {
                self.set("starting", &js.boolean(true))?;
                Ok(js.undefined())
            }
            _ => Err(js.error("TypeError", "Unknown managed worker fact")),
        }
    }

    fn unhold(&self) -> JsResult<J, ()> {
        self.js.opt_call(&self.runtime, "start", &[])?;
        self.set("start", &self.js.undefined())
    }

    fn mark_pending(&self, name: &J::Value) -> JsResult<J> {
        self.js.call(
            &self.option("team")?,
            "markPending",
            &[name.clone(), self.js.undefined()],
        )
    }

    fn launch(&self, name: J::Value) -> JsResult<J> {
        let js = self.js;
        self.set("status", &js.string("running"))?;
        let internal = self.helper("teamInternals", &[self.option("team")?])?;
        js.call(&internal, "trackSettlement", &[name, self.get("settled")?])?;
        let mut deadline = optional_deadline(js, self.option("workerTimeoutMs")?)?;
        if js.is_undefined(&deadline) {
            deadline = js.get(&js.new_instance("AbortController", &[])?, "signal")?;
        }
        self.set("deadline", &deadline)?;
        let signal = combine(js, &[self.controller_signal()?, deadline])?;
        let run = js.call(&self.instance, "runInput", &[self.runtime.clone(), signal])?;
        js.call(&self.instance, "followWorker", &[self.runtime.clone(), run])?;
        Ok(js.undefined())
    }

    fn run_input(&self, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let options = js.record(&[("signal", signal)])?;
        if !js.is_undefined(&js.get(&self.option("options")?, "onWorkerEvent")?) {
            let worker = self.clone();
            let observer = js.function(move |[event, _, _]| worker.observe(event))?;
            js.define(&options, "onEvent", &observer)?;
        }
        js.call(&self.get("session")?, "runPending", &[options])
    }

    fn observe(&self, event: J::Value) -> JsResult<J> {
        let js = self.js;
        let worker = self.clone();
        promise(js, |scope| async move {
            let owner = worker.clone();
            let callback = js.function(move |_| owner.worker_event(&event))?;
            let effect_worker = worker.clone();
            let pending = promise(js, |scope| async move {
                scope.checkpoint().await?;
                let effect = effect_worker.helper("callRustHost", &[js.string("teamWorkerEvent"), callback]);
                let _ = scope.wait_result(effect).await;
                Ok(js.undefined())
            })?;
            let timeout = observer_timeout(js, &worker.option("observerTimeoutMs")?)?;
            let deadline = worker.helper(
                "withTimeout",
                &[pending, timeout, js.string("worker event observer deadline")],
            );
            let _ = scope.wait_result(deadline).await;
            Ok(js.undefined())
        })
    }

    fn worker_event(&self, event: &J::Value) -> JsResult<J> {
        let js = self.js;
        let options = self.option("options")?;
        let observer = js.get(&options, "onWorkerEvent")?;
        if js.nullish(&observer) {
            return Ok(js.undefined());
        }
        js.invoke(&observer, &options, &[self.name()?, event.clone()])
    }

    fn start(&self, setup: J::Value) -> JsResult<J> {
        let js = self.js;
        let name = self.name()?;
        if !js.truthy(&self.policy("teamManagedStartWorker", Self::fact)?) {
            return Ok(js.undefined());
        }
        let context = js.record(&[("name", name), ("setup", setup)])?;
        self.task(
            "start",
            context,
            &[
                ("deliverDependencies", |worker, context, _| {
                    let worker = worker.clone();
                    promise(worker.js, |scope| worker.deliver_dependencies(scope, context))
                }),
                ("begin", |worker, _, _| {
                    worker
                        .js
                        .call(&worker.instance, "beginWorker", std::slice::from_ref(&worker.runtime))
                }),
                ("reportable", |worker, _, _| worker.handoff_reportable()),
                ("handoffFailed", |worker, _, message| {
                    worker.failed(message, worker.js.undefined())
                }),
                ("errorMessage", |worker, context, _| {
                    worker.error_message(worker.js.get(&context, "thrown")?)
                }),
                ("clearDependencies", |worker, _, _| {
                    worker.set("dependencies", &worker.js.array(&[])?)?;
                    Ok(worker.js.undefined())
                }),
            ],
        )
    }

    fn handoff_reportable(&self) -> JsResult<J> {
        let js = self.js;
        Ok(js.boolean(
            !js.truthy(&self.get("closing")?)
                && !js.truthy(&js.get(&self.option("signal")?, "aborted")?)
                && !js.equal(&self.get("inputOwnsSettlement")?, &js.boolean(true)),
        ))
    }

    async fn deliver_dependencies(self, scope: Scope<J>, context: J::Value) -> JsResult<J> {
        let js = self.js;
        let message = self.helper(
            "managedDependencyReport",
            &[self.get("dependencies")?, self.option("maxDependencyReportBytes")?],
        )?;
        if js.is_undefined(&message) {
            return Ok(js.undefined());
        }
        let signal = combine(
            js,
            &[
                js.get(&context, "setup")?,
                self.controller_signal()?,
                self.option("signal")?,
                optional_deadline(js, self.option("spawnTimeoutMs")?)?,
            ],
        )?;
        let pending = js.call(
            &self.option("team")?,
            "sendMessage",
            &[js.record(&[
                ("from", self.option("leadName")?),
                ("target", js.get(&context, "name")?),
                ("message", message),
                ("delivery", js.string("quiet")),
                ("signal", signal.clone()),
            ])?],
        )?;
        scope.wait_result(abortable(js, pending, &signal)).await?;
        js.call(&signal, "throwIfAborted", &[])
    }

    fn error_message(&self, error: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.is_instance(&error, &js.global_value("Error")?)? {
            js.get(&error, "message")
        } else {
            js.global_call("String", &[error])
        }
    }
}

fn observer_timeout<J: Js>(js: J, timeout: &J::Value) -> JsResult<J> {
    if js.type_of(timeout) != Type::Number
        || !js
            .numeric(timeout)
            .is_some_and(|value| value.is_finite() && value > 0.0)
    {
        return Err(js.error("RangeError", "settlement timeoutMs must be a positive finite number"));
    }
    Ok(timeout.clone())
}
