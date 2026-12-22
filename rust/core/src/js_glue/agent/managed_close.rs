use super::{Js, JsResult};
use crate::js_glue::{callback::bind_callback, promise::promise, team_signals::abortable};

pub(super) fn run<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let runtime = js.get(&args, "0")?;
    let host = js.get(&args, "2")?;
    let state = js.record(&[
        ("team", js.get(&host, "team")?),
        ("scheduling", js.get(&host, "scheduling")?),
        ("workers", js.get(&host, "workerRuntimes")?),
        ("session", js.get(&runtime, "session")?),
        ("name", js.get(&js.get(&runtime, "request")?, "name")?),
        ("runtime", runtime),
        ("host", host),
        ("reason", js.get(&args, "1")?),
        ("hooks", hooks),
    ])?;
    let callbacks = js.object()?;
    for name in [
        "begin",
        "cancel",
        "running",
        "wait",
        "settle",
        "publish",
        "draining",
        "retainUntilIdle",
        "detach",
        "releaseDependents",
        "closeSession",
    ] {
        let callback = bind_callback(js, &state, move |[state, value, signal]| {
            Close { js, state }.effect(name, value, signal)
        })?;
        js.set(&callbacks, name, &callback)?;
    }
    Close { js, state }.call("hooks", "managedTask", &[js.string("close"), callbacks])
}

struct Close<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Close<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn call(&self, key: &str, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get(key)?, method, args)
    }

    fn effect(self, name: &str, value: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let runtime = self.get("runtime")?;
        let target = self.get("name")?;
        match name {
            "begin" => {
                let status = js.get(&runtime, "status")?;
                js.set(&runtime, "closing", &js.boolean(true))?;
                js.call(&js.get(&runtime, "controller")?, "abort", &[self.get("reason")?])?;
                js.record(&[
                    ("status", status),
                    ("timeout", js.get(&self.get("host")?, "closeTimeoutMs")?),
                ])
            }
            "cancel" => abortable(
                js,
                self.call("team", "cancel", &[target, self.get("reason")?])?,
                &signal,
            ),
            "running" => js.get(&self.get("session")?, "isRunning"),
            "wait" => abortable(js, js.get(&runtime, "settled")?, &signal),
            "settle" => js.call(&runtime, "markSettled", &[]),
            "publish" => self.publish(&runtime, target, &value),
            "draining" => self.call("scheduling", "workerHasWork", &[runtime]),
            "retainUntilIdle" => self.retain(&runtime, target),
            "detach" => {
                if js.equal(&self.call("workers", "get", std::slice::from_ref(&target))?, &runtime) {
                    self.call("workers", "delete", std::slice::from_ref(&target))?;
                    self.detach(target)?;
                }
                Ok(js.undefined())
            }
            "releaseDependents" => {
                js.set(&runtime, "dependencies", &js.array(&[])?)?;
                self.call("scheduling", "releaseDependents", &[runtime])
            }
            _ => self.close_session(),
        }
    }

    fn detach(&self, target: J::Value) -> JsResult<J, ()> {
        if let Err(error) = self.call("team", "detach", &[target]) {
            self.js.caught(error)?;
        }
        Ok(())
    }

    fn publish(&self, runtime: &J::Value, target: J::Value, flags: &J::Value) -> JsResult<J> {
        let js = self.js;
        js.set(runtime, "status", &js.string("closed"))?;
        if js.truthy(&js.get(flags, "pending")?) {
            js.opt_call(runtime, "start", &[])?;
            js.set(runtime, "start", &js.undefined())?;
            self.call("team", "markPending", &[target.clone(), js.undefined()])?;
        }
        js.call(runtime, "markSettled", &[])?;
        let internals = self.call("hooks", "teamInternals", &[self.get("team")?])?;
        js.call(&internals, "releaseSlot", std::slice::from_ref(&target))?;
        self.call("hooks", "recordEvidence", std::slice::from_ref(runtime))?;
        if js.truthy(&js.get(flags, "cancelled")?) {
            let outcome = js.record(&[
                ("kind", js.string("failed")),
                ("status", js.string("cancelled")),
                ("message", js.string("Worker cancelled")),
            ])?;
            if !js.is_undefined(&js.get(runtime, "result")?) {
                js.define(&outcome, "text", &js.get(&js.get(runtime, "result")?, "text")?)?;
            }
            self.call("team", "recordOutcome", &[target, outcome])?;
        }
        Ok(js.undefined())
    }

    fn retain(&self, runtime: &J::Value, target: J::Value) -> JsResult<J> {
        let js = self.js;
        let writes = js.get(&js.get(runtime, "request")?, "writes")?;
        if js.numeric(&js.get(&writes, "length")?).unwrap_or_default() > 0.0 {
            self.call("scheduling", "retainWrites", std::slice::from_ref(runtime))?;
        }
        let idle = self.call("team", "whenIdle", &[target])?;
        let release = bind_callback(js, &self.state, move |[state, _, _]| Self { js, state }.release())?;
        let swallow = js.function(move |_| Ok(js.undefined()))?;
        let released = js.call(&idle, "then", &[release])?;
        js.call(&released, "catch", std::slice::from_ref(&swallow))?;
        if self.lifecycle()? {
            let idle = js.call(&idle, "catch", std::slice::from_ref(&swallow))?;
            let close = bind_callback(js, &self.state, move |[state, _, _]| {
                Self { js, state }.close_after_idle()
            })?;
            let close = js.call(&idle, "then", &[close])?;
            js.call(&close, "catch", &[swallow])?;
        }
        Ok(js.undefined())
    }

    fn release(self) -> JsResult<J> {
        let js = self.js;
        promise(js, |scope| async move {
            let runtime = self.get("runtime")?;
            self.call("scheduling", "releaseWrites", std::slice::from_ref(&runtime))?;
            if let Err(error) = self.detach_same_session() {
                js.caught(error)?;
            }
            scope
                .wait_result(self.call("scheduling", "releaseDependents", &[runtime]))
                .await?;
            Ok(js.undefined())
        })
    }

    fn detach_same_session(&self) -> JsResult<J, ()> {
        let js = self.js;
        let target = self.get("name")?;
        for member in js.elements(&self.call("team", "members", &[])?)? {
            if js.equal(&js.get(&member, "name")?, &target)
                && js.equal(
                    &js.get(&member, "conversationId")?,
                    &js.get(&self.get("session")?, "conversationId")?,
                )
            {
                return self.detach(target);
            }
        }
        Ok(())
    }

    fn lifecycle(&self) -> JsResult<J, bool> {
        Ok(self
            .js
            .truthy(&self.call("hooks", "sessionLifecycle", &[self.get("session")?])?))
    }

    fn close_after_idle(self) -> JsResult<J> {
        let js = self.js;
        promise(js, |scope| async move {
            scope.wait_result(self.call("session", "whenIdle", &[])).await?;
            scope.wait_result(self.call("session", "close", &[])).await
        })
    }

    fn close_session(self) -> JsResult<J> {
        let js = self.js;
        if !self.lifecycle()? {
            return Ok(js.undefined());
        }
        promise(js, |scope| async move {
            scope.wait_result(self.call("session", "close", &[])).await?;
            Ok(js.undefined())
        })
    }
}
