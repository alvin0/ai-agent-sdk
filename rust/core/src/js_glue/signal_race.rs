//! Cancellation helpers the team and managed-worker hosts call from JavaScript.

use super::{
    Js, JsResult,
    callback::CallbackScope,
    promise::{Deferred, promise},
    team_signals,
};

const DEFAULT_TIMEOUT_CODE: &str = "TEAM_OPERATION_TIMEOUT";

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let first = js.get_static(args, "1")?;
    match operation.as_str() {
        "abortable" => abortable(js, first, js.get_static(args, "2")?),
        "managedAbortable" => team_signals::abortable(js, first, &js.get_static(args, "2")?),
        "combine" => team_signals::combine(js, &js.elements(&first)?),
        "withTimeout" => with_timeout(js, first, args),
        _ => Err(js.error("TypeError", "Unknown team signal operation")),
    }
}

/// Settle with `pending`, or reject as soon as `signal` aborts.
/// The team form rejects with the signal's own reason and leaves `pending` to its owner.
fn abortable<J: Js>(js: J, pending: J::Value, signal: J::Value) -> JsResult<J> {
    let promises = js.global_value("Promise")?;
    if js.is_undefined(&signal) {
        return js.call(&promises, "resolve", &[pending]);
    }
    if js.truthy(&js.get(&signal, "aborted")?) {
        return js.call(&promises, "reject", &[js.get(&signal, "reason")?]);
    }
    let Deferred {
        promise,
        resolve,
        reject,
    } = Deferred::new(js)?;
    let abort = {
        let (signal, reject) = (signal.clone(), reject.clone());
        js.function(move |_| js.invoke(&reject, &js.undefined(), &[js.get(&signal, "reason")?]))?
    };
    let once = js.record(&[("once", js.boolean(true))])?;
    js.call(&signal, "addEventListener", &[js.string("abort"), abort.clone(), once])?;
    let settle = |done: J::Value| {
        let (signal, abort) = (signal.clone(), abort.clone());
        js.function(move |[value, _, _]| {
            js.call(&signal, "removeEventListener", &[js.string("abort"), abort.clone()])?;
            js.invoke(&done, &js.undefined(), &[value])
        })
    };
    js.call(&pending, "then", &[settle(resolve)?, settle(reject)?])?;
    Ok(promise)
}

/// Wait for `pending` under a Rust-owned team deadline.
fn with_timeout<J: Js>(js: J, pending: J::Value, args: &J::Value) -> JsResult<J> {
    let code = js.get_static(args, "4")?;
    let code = if js.is_undefined(&code) {
        js.string(DEFAULT_TIMEOUT_CODE)
    } else {
        code
    };
    let deadline = js.record(&[
        ("timeout", js.get_static(args, "2")?),
        ("message", js.get_static(args, "3")?),
        ("code", code),
    ])?;
    let hooks = js.get_static(args, "5")?;
    promise(js, move |scope| async move {
        let runtime = js.call(&hooks, "requireRustRuntime", &[])?;
        let task = js.call(&runtime, "teamDeadlineTask", &[js.stringify(deadline)?])?;
        let state = js.object()?;
        let mut lifetime = CallbackScope::new(js);
        let settle = {
            let state = state.clone();
            lifetime.function(move |_| store_settled(js, state.clone(), pending.clone()))?
        };
        let callbacks = js.new_instance("Map", &[])?;
        js.call_static(&callbacks, "set", &[js.string("settle"), settle])?;
        let host = js.call(&hooks, "createRustHost", &[js.record(&[("callbacks", callbacks)])?])?;
        let options = js.record(&[
            ("opaqueErrors", js.boolean(true)),
            ("rehydrateUnhandledError", js.get_static(&hooks, "rehydrateTeamFault")?),
        ])?;
        scope
            .wait_result(js.call(&hooks, "runRustTask", &[task, host, options]))
            .await?;
        drop(lifetime);
        js.get_static(&state, "result")
    })
}

/// Wait for `pending` and keep its value as the deadline's result.
fn store_settled<J: Js>(js: J, state: J::Value, pending: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let value = scope.wait_result(Ok(pending)).await?;
        js.set_static(&state, "result", &value)?;
        Ok(js.undefined())
    })
}
