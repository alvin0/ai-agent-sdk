//! A tool's timeout timer: Rust owns the wait, the host schedule fires
//! `expire`, and the returned function cancels both.

use super::{Js, JsResult};

pub(super) fn start<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let at = |key: &'static str| js.get_static(args, key);
    let (milliseconds, expire, schedule, hooks) = (at("0")?, at("1")?, at("2")?, at("3")?);
    let schedule = if js.is_undefined(&schedule) {
        default_schedule(js)?
    } else {
        schedule
    };
    let runtime = js.call(&hooks, "requireToolRuntime", &[])?;
    let controller = js.new_instance("AbortController", &[])?;
    let state = js.record(&[("dispose", js.function(move |_| Ok(js.undefined()))?)])?;
    let host = js.object()?;
    js.spread(&host, js.call(&hooks, "createRustHost", &[js.object()?])?)?;
    js.set_static(
        &host,
        "sleep",
        &sleep(js, &state, [milliseconds.clone(), expire, schedule])?,
    )?;
    let whole = js.call(&js.global_value("Math")?, "trunc", &[milliseconds])?;
    let task = js.call(&runtime, "toolTimer", &[whole])?;
    let options = js.record(&[("signal", js.get_static(&controller, "signal")?)])?;
    let wait = js.call(&hooks, "runRustTask", &[task, host, options])?;
    // The operation that owns this timer owns abort and error reporting.
    js.call(&wait, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
    js.function(move |_| {
        js.call(&state, "dispose", &[])?;
        js.call(&controller, "abort", &[])
    })
}

/// `setTimeout` with a cancel function.
fn default_schedule<J: Js>(js: J) -> JsResult<J> {
    js.function(move |[milliseconds, expire, _]| {
        let timer = js.call(&js.global()?, "setTimeout", &[expire, milliseconds])?;
        js.function(move |_| js.call(&js.global()?, "clearTimeout", std::slice::from_ref(&timer)))
    })
}

/// The host sleep: schedule `expire` after the timeout; an abort rejects the wait.
fn sleep<J: Js>(js: J, state: &J::Value, [milliseconds, expire, schedule]: [J::Value; 3]) -> JsResult<J> {
    let state = state.clone();
    js.function(move |[_, signal, _]| {
        let (state, milliseconds, expire, schedule) =
            (state.clone(), milliseconds.clone(), expire.clone(), schedule.clone());
        let executor = js.function(move |[resolve, reject, _]| {
            let fire = fired(js, expire.clone(), resolve)?;
            let dispose = js.invoke(&schedule, &js.undefined(), &[milliseconds.clone(), fire])?;
            js.set_static(&state, "dispose", &dispose)?;
            let abort = aborted(js, signal.clone(), reject)?;
            let once = js.record(&[("once", js.boolean(true))])?;
            js.call(&signal, "addEventListener", &[js.string("abort"), abort, once])?;
            Ok(js.undefined())
        })?;
        js.new_instance("Promise", &[executor])
    })
}

fn fired<J: Js>(js: J, expire: J::Value, resolve: J::Value) -> JsResult<J> {
    js.function(move |_| {
        js.invoke(&expire, &js.undefined(), &[])?;
        js.invoke(&resolve, &js.undefined(), &[])
    })
}

fn aborted<J: Js>(js: J, signal: J::Value, reject: J::Value) -> JsResult<J> {
    js.function(move |_| js.invoke(&reject, &js.undefined(), &[js.get_static(&signal, "reason")?]))
}
