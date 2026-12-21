use super::{Js, JsResult, Scope};
use crate::js_glue::{callback::callback_with, promise::Deferred};
use std::slice::from_ref;

pub(super) struct OperationScope<J: Js> {
    pub signal: J::Value,
    listener: J::Value,
}

impl<J: Js> OperationScope<J> {
    pub(super) fn open(js: J, parent: J::Value, timeout: J::Value) -> JsResult<J, Self> {
        if js.numeric(&timeout).is_some_and(|ms| ms > f64::from(u32::MAX)) {
            return Err(js.error(
                "RangeError",
                "MCP server operation timeout exceeds the unsigned 32-bit limit",
            ));
        }
        let controller = js.new_instance("AbortController", &[])?;
        let signal = any(js, &[parent, js.get(&controller, "signal")?])?;
        let expire = callback_with(js, &controller, |js, controller, _| {
            let error = js.new_instance(
                "DOMException",
                &[
                    js.string("The operation was aborted due to timeout"),
                    js.string("TimeoutError"),
                ],
            )?;
            js.call(&controller, "abort", &[error])
        })?;
        let timer = js.global_call("setTimeout", &[expire, timeout])?;
        js.opt_call(&timer, "unref", &[])?;
        let state = js.record(&[("signal", signal.clone()), ("timer", timer)])?;
        let listener = callback_with(js, &state, |js, state, _| {
            js.clear_timer(js.get(&state, "timer")?)?;
            js.unlisten(&js.get(&state, "signal")?, &js.get(&state, "listener")?)?;
            Ok(js.undefined())
        })?;
        js.set(&state, "listener", &listener)?;
        js.listen(&signal, &listener)?;
        let scope = Self { signal, listener };
        if js.truthy(&js.get(&scope.signal, "aborted")?) {
            scope.dispose(js)?;
        }
        Ok(scope)
    }

    pub(super) fn dispose(&self, js: J) -> JsResult<J, ()> {
        js.invoke(&self.listener, &js.undefined(), &[])?;
        Ok(())
    }

    pub(super) fn expose(self, js: J) -> JsResult<J> {
        js.record(&[("signal", self.signal), ("dispose", self.listener)])
    }
}

pub(super) async fn race<J: Js>(
    js: J,
    scope: &Scope<J>,
    input: (J::Value, &J::Value),
    teardown: (J::Value, J::Value),
) -> JsResult<J> {
    let (pending, signal) = input;
    let (settle, timeout) = teardown;
    let cancellation = any(js, from_ref(signal))?;
    let result = race_pending(js, scope, &pending, cancellation).await;
    if result.is_err() && js.truthy(&js.get(signal, "aborted")?) {
        scope
            .wait_result(js.invoke(&settle, &js.undefined(), &[pending, timeout]))
            .await?;
    }
    result
}

async fn race_pending<J: Js>(js: J, scope: &Scope<J>, pending: &J::Value, cancellation: J::Value) -> JsResult<J> {
    if js.truthy(&js.get(&cancellation, "aborted")?) {
        return Err(js.throw(abort_reason(js, &cancellation)?));
    }
    let Deferred {
        promise,
        resolve,
        reject,
    } = Deferred::new(js)?;
    let state = js.record(&[("signal", cancellation.clone()), ("reject", reject.clone())])?;
    let abort = callback_with(js, &state, |js, state, _| {
        let signal = js.get(&state, "signal")?;
        js.invoke(
            &js.get(&state, "reject")?,
            &js.undefined(),
            &[abort_reason(js, &signal)?],
        )
    })?;
    js.listen(&cancellation, &abort)?;
    let result = js.call(pending, "then", &[resolve, reject]);
    let result = match result {
        Ok(_) => scope.wait_result(Ok(promise)).await,
        Err(error) => Err(error),
    };
    js.unlisten(&cancellation, &abort)?;
    result
}

fn any<J: Js>(js: J, signals: &[J::Value]) -> JsResult<J> {
    js.call(&js.global_value("AbortSignal")?, "any", &[js.array(signals)?])
}

fn abort_reason<J: Js>(js: J, signal: &J::Value) -> JsResult<J> {
    let reason = js.get(signal, "reason")?;
    if js.nullish(&reason) {
        js.new_instance("Error", &[js.string("MCP server operation aborted")])
    } else {
        Ok(reason)
    }
}
