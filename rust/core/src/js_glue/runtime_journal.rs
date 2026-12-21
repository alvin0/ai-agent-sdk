mod delivery;

use super::{
    Js, JsResult,
    callback::callback_with,
    promise::{Scope, promise},
};
use std::future::Future;

#[derive(Clone)]
struct Journal<J: Js> {
    js: J,
    data: J::Value,
}

/// `runtimeJournal(options, runtime)`: the runtime's `journal` and `task` join the hooks first.
pub(super) fn open_with<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let runtime = js.get(args, "1")?;
    if !js.nullish(&runtime) {
        for name in ["journal", "task"] {
            js.set(&hooks, name, &js.get(&runtime, name)?)?;
        }
    }
    open(js, js.get(args, "0")?, hooks)
}

pub(super) fn open<J: Js>(js: J, options: J::Value, hooks: J::Value) -> JsResult<J> {
    let resources = js.record(&[("current", js.undefined())])?;
    let data = js.record(&[
        ("hooks", hooks),
        ("resources", resources.clone()),
        ("writes", js.new_instance("Map", &[])?),
        ("deliveries", js.new_instance("Map", &[])?),
        ("tail", js.call(&js.global_value("Promise")?, "resolve", &[])?),
    ])?;
    let journal = Journal { js, data };
    let effects = journal.hook("runtimeDiskEffects", &[options.clone(), resources])?;
    let callbacks = js.new_instance("Map", &[effects])?;
    for name in ["takeTimer", "schedule", "dropReceipts"] {
        let method = journal.bind(move |journal, args| journal.callback(name, arg(js, args, 0)))?;
        js.call(
            &callbacks,
            "set",
            &[js.string(&format!("runtimeJournal.{name}")), method],
        )?;
    }
    let fault = journal.bind(move |journal, args| {
        journal.hook(
            "runtimeJournalFault",
            &[arg(js, args, 0), arg(js, args, 1), journal.get("failed")?],
        )
    })?;
    let config = js.object()?;
    js.copy_except(&config, &options, &["now", "segmentId"])?;
    let state = journal.hook("journal", &[config, callbacks, fault])?;
    journal.set("state", &state)?;
    let result = js.object()?;
    for name in ["ready", "stage", "export", "shutdown", "current"] {
        let method = journal.bind(move |journal, args| {
            let first = arg(js, args, 0);
            match name {
                "ready" => promise(js, |scope| async move {
                    scope.wait_result(journal.with_abort("ready", first)).await?;
                    Ok(js.undefined())
                }),
                "stage" => {
                    journal.policy("available", js.null())?;
                    let item = journal.hook("captureItem", &[first])?;
                    journal.stage(item)
                }
                "export" => promise(js, |scope| journal.export(scope, first, arg(js, args, 1))),
                "shutdown" => journal.shutdown(first),
                _ => js.get(&journal.get("resources")?, "current"),
            }
        })?;
        js.set(&result, name, &method)?;
    }
    Ok(result)
}

fn arg<J: Js>(js: J, args: &[J::Value], index: usize) -> J::Value {
    args.get(index).cloned().unwrap_or_else(|| js.undefined())
}

impl<J: Js> Journal<J> {
    fn bind(&self, call: impl Fn(Self, &[J::Value]) -> JsResult<J> + 'static) -> JsResult<J> {
        callback_with(self.js, &self.data, move |js, data, args| call(Self { js, data }, args))
    }

    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.data, key)
    }

    fn set(&self, key: &str, value: &J::Value) -> JsResult<J, ()> {
        self.js.set(&self.data, key, value)
    }

    fn hook(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("hooks")?, name, args)
    }

    fn policy(&self, name: &str, input: J::Value) -> JsResult<J> {
        self.js
            .call(&self.get("state")?, "policy", &[self.js.string(name), input])
    }

    fn task(&self, name: &str, input: J::Value, signal: J::Value) -> JsResult<J> {
        self.js
            .call(&self.get("state")?, "task", &[self.js.string(name), input, signal])
    }

    fn with_abort(&self, name: &str, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let check = super::callback::bind_callback(js, &signal, move |[signal, _, _]| check_abort(js, &signal))?;
        let callbacks = callback_map(js, &[("runtimeJournal.checkAbort", check)])?;
        js.call(
            &self.get("state")?,
            "task",
            &[js.string(name), js.null(), js.undefined(), callbacks],
        )
    }

    fn stage(&self, item: J::Value) -> JsResult<J> {
        let js = self.js;
        let claim = self.policy("claimStage", item.clone())?;
        let writes = self.get("writes")?;
        let key = js.get(&claim, "id")?;
        match js.text(&js.get(&claim, "kind")?).as_deref() {
            Some("done") => return js.call(&js.global_value("Promise")?, "resolve", &[]),
            Some("join") => return js.call(&writes, "get", &[key]),
            _ => {}
        }
        let task = self.enqueue(move |scope, journal| async move {
            let result = scope.wait_result(journal.task("stage", item, js.undefined())).await;
            match result {
                Ok(_) => Ok(js.undefined()),
                Err(error) => journal.stage_failure(error),
            }
        })?;
        js.call(&writes, "set", &[key.clone(), task.clone()])?;
        let data = js.record(&[("writes", writes), ("id", key)])?;
        let release = super::callback::bind_callback(js, &data, move |[data, _, _]| {
            js.call(&js.get(&data, "writes")?, "delete", &[js.get(&data, "id")?])?;
            Ok(js.undefined())
        })?;
        js.call(&task, "then", &[release.clone(), release])?;
        Ok(task)
    }

    fn stage_failure(&self, error: J::Error) -> JsResult<J> {
        let js = self.js;
        if js.truthy(&self.policy("isFailed", js.null())?) && js.nullish(&self.get("failed")?) {
            let value = js.caught(error)?;
            self.set("failed", &value)?;
            Err(js.throw(value))
        } else {
            Err(error)
        }
    }

    fn enqueue<F, Fut>(&self, operation: F) -> JsResult<J>
    where
        F: FnOnce(Scope<J>, Self) -> Fut + 'static,
        Fut: Future<Output = JsResult<J>> + 'static,
    {
        let js = self.js;
        let once = std::cell::Cell::new(Some(operation));
        let next = self.bind(move |journal, _| {
            let Some(operation) = once.take() else {
                return Ok(js.undefined());
            };
            promise(js, |scope| operation(scope, journal))
        })?;
        let task = js.call(&self.get("tail")?, "then", &[next])?;
        let tail = ignore(js, &task)?;
        self.set("tail", &tail)?;
        Ok(task)
    }

    fn callback(&self, name: &str, payload: J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "takeTimer" => Ok(js.boolean(false)),
            "schedule" => self.schedule(&payload),
            _ => {
                let deliveries = self.get("deliveries")?;
                for key in js.elements(&payload)? {
                    js.call(&deliveries, "delete", &[key])?;
                }
                Ok(js.undefined())
            }
        }
    }

    fn schedule(&self, payload: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.equal(&js.get(payload, "action")?, &js.string("immediate")) {
            js.opt_call(&self.get("timer")?, "abort", &[])?;
            self.set("timer", &js.undefined())?;
            return self.sync();
        }
        let controller = js.new_instance("AbortController", &[])?;
        self.set("timer", &controller)?;
        let wait = self.task("wait", js.get(payload, "interval")?, js.get(&controller, "signal")?)?;
        let elapsed = self.bind(move |journal, _| {
            journal.set("timer", &js.undefined())?;
            journal.policy("timer", js.null())?;
            journal.sync()
        })?;
        js.call(&wait, "then", &[elapsed, js.function(move |_| Ok(js.undefined()))?])?;
        Ok(js.undefined())
    }

    fn sync(&self) -> JsResult<J> {
        let js = self.js;
        let pending = self.enqueue(move |scope, journal| async move {
            scope
                .wait_result(journal.task("sync", js.null(), js.undefined()))
                .await?;
            Ok(js.undefined())
        })?;
        let fail = self.bind(move |journal, args| {
            journal.policy("failed", js.null())?;
            journal.set("failed", &arg(js, args, 0))?;
            Ok(js.undefined())
        })?;
        js.call(&pending, "catch", &[fail])?;
        Ok(js.undefined())
    }

    fn shutdown(&self, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let prior = self.get("shutdown")?;
        if !js.is_undefined(&prior) {
            return Ok(prior);
        }
        self.policy("beginClose", js.null())?;
        js.opt_call(&self.get("timer")?, "abort", &[])?;
        let journal = self.clone();
        let pending = promise(js, |scope| journal.close(scope, signal))?;
        self.set("shutdown", &pending)?;
        Ok(pending)
    }

    async fn close(self, scope: Scope<J>, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let array = js.global_value("Array")?;
        let writes = js.call(&array, "from", &[js.call(&self.get("writes")?, "values", &[])?])?;
        let receipts = js.call(
            &array,
            "from",
            &[
                js.call(&self.get("deliveries")?, "values", &[])?,
                js.function(move |[receipt, _, _]| js.get(&receipt, "promise"))?,
            ],
        )?;
        let pending = js.call(&writes, "concat", &[receipts])?;
        scope
            .wait_result(js.call(&js.global_value("Promise")?, "allSettled", &[pending]))
            .await?;
        scope
            .wait_result(self.enqueue(move |scope, journal| async move {
                let result = scope.wait_result(journal.with_abort("close", signal)).await;
                js.opt_call(&journal.get("timer")?, "abort", &[])?;
                js.call(&journal.get("writes")?, "clear", &[])?;
                js.call(&journal.get("deliveries")?, "clear", &[])?;
                result.map(|_| js.undefined())
            }))
            .await
    }
}

fn check_abort<J: Js>(js: J, signal: &J::Value) -> JsResult<J> {
    if js.truthy(&js.opt_get(signal, "aborted")?) {
        let reason = js.get(signal, "reason")?;
        return Err(if js.nullish(&reason) {
            js.error("Error", "runtime observation journal aborted")
        } else {
            js.throw(reason)
        });
    }
    Ok(js.undefined())
}

fn ignore<J: Js>(js: J, pending: &J::Value) -> JsResult<J> {
    js.call(pending, "catch", &[js.function(move |_| Ok(js.undefined()))?])
}

fn callback_map<J: Js>(js: J, entries: &[(&str, J::Value)]) -> JsResult<J> {
    let entries = entries
        .iter()
        .map(|(name, run)| js.array(&[js.string(name), run.clone()]))
        .collect::<JsResult<J, Vec<_>>>()?;
    js.new_instance("Map", &[js.array(&entries)?])
}
