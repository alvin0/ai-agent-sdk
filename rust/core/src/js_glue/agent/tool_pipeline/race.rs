use super::{Js, JsResult, Pipeline};
use crate::js_glue::{
    callback::bind_callback,
    promise::{Deferred, Scope, promise},
};

pub(in crate::js_glue::agent) fn race<J: Js>(js: J, pending: J::Value, signal: J::Value, direct: bool) -> JsResult<J> {
    let result = race_inner(js, pending, signal, direct);
    match result {
        Ok(result) => Ok(result),
        Err(error) => js.call(&js.global_value("Promise")?, "reject", &[js.caught(error)?]),
    }
}

fn race_inner<J: Js>(js: J, pending: J::Value, signal: J::Value, direct: bool) -> JsResult<J> {
    let ignore = js.function(move |_| Ok(js.undefined()))?;
    if direct {
        js.call(&pending, "catch", std::slice::from_ref(&ignore))?;
    }
    if js.truthy(&js.get(&signal, "aborted")?) {
        if !direct {
            js.call(&pending, "catch", &[ignore])?;
        }
        return Err(js.throw(reason(js, &signal, direct)?));
    }
    let watched = if direct {
        signal
    } else {
        js.combine_abort_signals(&[signal])?
    };
    let result = Deferred::new(js)?;
    let state = js.record(&[("signal", watched.clone()), ("reject", result.reject.clone())])?;
    let abort = bind_callback(js, &state, move |[state, _, _]| {
        let signal = js.get(&state, "signal")?;
        js.unlisten(&signal, &js.get(&state, "abort")?)?;
        js.invoke(
            &js.get(&state, "reject")?,
            &js.undefined(),
            &[reason(js, &signal, direct)?],
        )
    })?;
    js.set(&state, "abort", &abort)?;
    js.listen(&watched, &abort)?;
    let wrap = |settle| {
        let state = js.record(&[
            ("signal", watched.clone()),
            ("abort", abort.clone()),
            ("settle", settle),
        ])?;
        bind_callback(js, &state, move |[state, value, _]| {
            js.unlisten(&js.get(&state, "signal")?, &js.get(&state, "abort")?)?;
            js.invoke(&js.get(&state, "settle")?, &js.undefined(), &[value])
        })
    };
    if let Err(error) = js.call(&pending, "then", &[wrap(result.resolve)?, wrap(result.reject)?]) {
        let error = js.caught(error)?;
        js.unlisten(&watched, &abort)?;
        return Err(js.throw(error));
    }
    Ok(result.promise)
}

fn reason<J: Js>(js: J, signal: &J::Value, direct: bool) -> JsResult<J> {
    let reason = js.get(signal, "reason")?;
    if js.nullish(&reason) {
        js.new_instance(
            "Error",
            &[js.string(if direct { "tool call aborted" } else { "tool timed out" })],
        )
    } else {
        Ok(reason)
    }
}

impl<J: Js> Pipeline<J> {
    pub(super) fn with_timeout(
        &self,
        timeout: J::Value,
        outer: J::Value,
        (run, options): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let hooks = self.hooks.clone();
        promise(js, move |scope| async move {
            let pipeline = Self { js, hooks };
            let deadline = BodyDeadline::new(&pipeline, timeout, outer, options)?;
            deadline.run(&pipeline, &scope, run).await
        })
    }
}

struct BodyDeadline<J: Js> {
    timeout: J::Value,
    outer: J::Value,
    expiry: J::Value,
    dispose: J::Value,
    teardown: J::Value,
}

impl<J: Js> BodyDeadline<J> {
    fn new(pipeline: &Pipeline<J>, timeout: J::Value, outer: J::Value, options: J::Value) -> JsResult<J, Self> {
        let js = pipeline.js;
        let teardown = js.get(&options, "teardownTimeoutMs")?;
        if js.is_undefined(&timeout) {
            return Ok(Self {
                timeout,
                outer,
                expiry: js.undefined(),
                dispose: js.undefined(),
                teardown,
            });
        }
        let controller = js.new_instance("AbortController", &[])?;
        let expiry = js.get(&controller, "signal")?;
        let state = js.record(&[("controller", controller), ("timeout", timeout.clone())])?;
        let expire = bind_callback(js, &state, move |[state, _, _]| {
            let message = js.call(
                &js.string("tool timed out after "),
                "concat",
                &[js.get(&state, "timeout")?, js.string("ms")],
            )?;
            let error = js.new_instance("Error", &[message])?;
            js.call(&js.get(&state, "controller")?, "abort", &[error])
        })?;
        let waits = js.get(&options, "waits")?;
        let scheduler = if js.nullish(&waits) {
            js.undefined()
        } else {
            js.call(&js.get(&waits, "timer")?, "bind", &[waits])?
        };
        let dispose = pipeline.hook("startToolTimer", &[timeout.clone(), expire, scheduler])?;
        Ok(Self {
            timeout,
            outer,
            expiry,
            dispose,
            teardown,
        })
    }

    async fn run(&self, pipeline: &Pipeline<J>, scope: &Scope<J>, run: J::Value) -> JsResult<J> {
        let js = pipeline.js;
        if js.is_undefined(&self.timeout) {
            return scope
                .wait_result(js.invoke(&run, &js.undefined(), std::slice::from_ref(&self.outer)))
                .await;
        }
        let result = self.race(pipeline, scope, run).await.map_err(|error| js.caught(error));
        js.invoke(&self.dispose, &js.undefined(), &[])?;
        result.map_err(|error| match error {
            Ok(error) => js.throw(error),
            Err(error) => error,
        })
    }

    async fn race(&self, pipeline: &Pipeline<J>, scope: &Scope<J>, run: J::Value) -> JsResult<J> {
        let js = pipeline.js;
        let signal = js.combine_abort_signals(&[self.outer.clone(), self.expiry.clone()])?;
        let pending = js.invoke(&run, &js.undefined(), std::slice::from_ref(&signal))?;
        let result = scope.wait_result(race(js, pending.clone(), signal, false)).await;
        let error = match result {
            Ok(value) => {
                return if pipeline.aborted(&self.expiry)? {
                    self.timed_out(pipeline)
                } else {
                    Ok(value)
                };
            }
            Err(error) => js.caught(error)?,
        };
        let timed_out = pipeline.aborted(&self.expiry)?;
        if !timed_out && !pipeline.aborted(&self.outer)? {
            return Err(js.throw(error));
        }
        js.invoke(&self.dispose, &js.undefined(), &[])?;
        let wait = pipeline.hook("waitForSettlement", &[pending.clone(), self.teardown.clone()])?;
        if !js.truthy(&scope.wait_result(Ok(wait)).await?) {
            let action = if timed_out {
                "tool ignored timeout cancellation for more than "
            } else {
                "tool ignored cancellation for more than "
            };
            let message = pipeline.concat(
                action,
                self.teardown.clone(),
                "ms; the in-process operation may still be running",
            )?;
            let options = js.record(&[("cause", error)])?;
            let fault = js.call(
                &js.get(&pipeline.hooks, "ToolError")?,
                "fatal",
                &[message, js.string("TOOL_TEARDOWN_TIMEOUT"), options],
            )?;
            return Err(js.throw(fault));
        }
        if timed_out {
            self.timed_out(pipeline)
        } else {
            scope.wait_result(Ok(pending)).await
        }
    }

    fn timed_out(&self, pipeline: &Pipeline<J>) -> JsResult<J> {
        let message = pipeline.concat("the tool exceeded its ", self.timeout.clone(), "ms time limit")?;
        pipeline.failure(message, "TOOL_TIMEOUT")
    }
}
