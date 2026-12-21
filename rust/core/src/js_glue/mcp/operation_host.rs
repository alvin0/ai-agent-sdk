use super::{Js, JsResult, freeze, invoke};
use crate::js_glue::{
    callback::bind_callback,
    promise::{Scope, promise, race_abort},
};
use std::slice::from_ref;

pub(super) fn dispatch<J: Js>(js: J, name: &str, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let arg = |key| js.get(args, key);
    match name {
        "operationScope" => deadline_scope(js, &hooks, [arg("0")?, arg("1")?, arg("2")?]),
        "operationDeadline" => {
            let operation = arg("0")?;
            let args = [arg("1")?, arg("2")?, arg("3")?];
            promise(js, |scope| async move {
                deadline(js, &scope, (&hooks, args), |signal| {
                    js.invoke(&operation, &js.undefined(), from_ref(&signal))
                })
                .await
            })
        }
        _ => match race_abort(js, &arg("0")?, arg("1")?, "MCP operation aborted") {
            Ok(pending) => Ok(pending),
            Err(error) => {
                let value = js.caught(error)?;
                js.call(&arg("0")?, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
                js.call(&js.global_value("Promise")?, "reject", &[value])
            }
        },
    }
}

fn deadline_scope<J: Js>(js: J, hooks: &J::Value, [timeout, message, caller]: [J::Value; 3]) -> JsResult<J> {
    invoke(
        js,
        hooks,
        "timeoutMilliseconds",
        &[timeout.clone(), js.string("timeoutMs")],
    )?;
    let controller = js.new_instance("AbortController", &[])?;
    let error = js.construct(&js.get(hooks, "McpOperationTimeoutError")?, &[message])?;
    let state = js.record(&[("controller", controller.clone()), ("error", error)])?;
    let expire = bind_callback(js, &state, move |[state, _, _]| {
        js.call(&js.get(&state, "controller")?, "abort", &[js.get(&state, "error")?])
    })?;
    let timer = js.global_call("setTimeout", &[expire, timeout])?;
    let signal = signal(js, &controller, caller)?;
    let state = js.record(&[("timer", timer), ("signal", signal.clone())])?;
    let dispose = bind_callback(js, &state, move |[state, _, _]| {
        let timer = js.get(&state, "timer")?;
        if !js.is_undefined(&timer) {
            js.set(&state, "timer", &js.undefined())?;
            js.clear_timer(timer)?;
            js.unlisten(&js.get(&state, "signal")?, &js.get(&state, "dispose")?)?;
            js.set(&state, "dispose", &js.undefined())?;
        }
        Ok(js.undefined())
    })?;
    js.set(&state, "dispose", &dispose)?;
    js.listen(&signal, &dispose)?;
    if js.truthy(&js.get(&signal, "aborted")?) {
        js.invoke(&dispose, &js.undefined(), &[])?;
    }
    freeze(js, js.record(&[("signal", signal), ("dispose", dispose)])?)
}

pub(super) async fn deadline<J: Js>(
    js: J,
    scope: &Scope<J>,
    (hooks, [timeout, message, caller]): (&J::Value, [J::Value; 3]),
    operation: impl FnOnce(J::Value) -> JsResult<J>,
) -> JsResult<J> {
    invoke(
        js,
        hooks,
        "timeoutMilliseconds",
        &[timeout.clone(), js.string("timeoutMs")],
    )?;
    let controller = js.new_instance("AbortController", &[])?;
    let signal = signal(js, &controller, caller.clone())?;
    // timeoutMilliseconds has already admitted a single host timer.
    // Only the actual operation needs promise reactions. Its value stays
    // opaque, including thenables and exceptions from the transport.
    js.call_static(&signal, "throwIfAborted", &[])?;
    let constructor = js.get_static(hooks, "McpOperationTimeoutError")?;
    let expire = js.function(move |_| {
        let error = js.construct(&constructor, from_ref(&message))?;
        js.call_static(&controller, "abort", from_ref(&error))
    })?;
    let timer = js.global_call("setTimeout", &[expire, timeout])?;
    let result = match operation(signal.clone()) {
        Ok(value) => scope.wait_or_abort(value, &signal).await,
        Err(error) => Err(error),
    };
    js.clear_timer(timer)?;
    result
}

fn signal<J: Js>(js: J, controller: &J::Value, caller: J::Value) -> JsResult<J> {
    let signal = js.get(controller, "signal")?;
    if js.is_undefined(&caller) {
        Ok(signal)
    } else {
        js.combine_abort_signals(&[caller, signal])
    }
}
