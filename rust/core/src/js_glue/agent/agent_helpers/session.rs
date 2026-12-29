//! Session support helpers: idle waiters and
//! the open/settled lease kept when no persistent runtime state exists.

use super::super::super::{Js, JsResult, callback::callback_with, promise::Deferred};
use super::{hook, policy};

pub(super) fn dispatch<J: Js>(js: J, action: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let at = |index: &str| js.get(args, index);
    match action {
        "idle.init" => {
            let this = at("1")?;
            js.set(&this, "waiters", &js.construct(&js.global_value("Set")?, &[])?)?;
            js.set(&this, "isRunning", &at("2")?).map(|()| js.undefined())
        }
        "idle.when" => when_idle(js, &at("1")?, at("2")?),
        "idle.release" => {
            let waiters = js.get(&at("1")?, "waiters")?;
            let pending =
                js.elements(&js.call(&js.global_value("Array")?, "from", std::slice::from_ref(&waiters))?)?;
            js.call(&waiters, "clear", &[])?;
            for resolve in pending {
                js.invoke(&resolve, &js.undefined(), &[])?;
            }
            Ok(js.undefined())
        }
        "lease" => lease(js, hooks),
        _ => Err(js.error("TypeError", "Unknown session helper command")),
    }
}

/// Resolves once the session stops running, or rejects with the signal's reason.
fn when_idle<J: Js>(js: J, this: &J::Value, signal: J::Value) -> JsResult<J> {
    let promise = js.global_value("Promise")?;
    if !js.truthy(&js.call(this, "isRunning", &[])?) {
        return js.call(&promise, "resolve", &[]);
    }
    if js.truthy(&js.opt_get(&signal, "aborted")?) {
        return js.call(&promise, "reject", &[js.get(&signal, "reason")?]);
    }
    let deferred = Deferred::new(js)?;
    if let Err(error) = wait(js, this, &signal, &deferred) {
        let error = js.caught(error)?;
        js.invoke(&deferred.reject, &js.undefined(), &[error])?;
    }
    Ok(deferred.promise)
}

/// The executor body: one waiter that `release` or the signal settles exactly once.
fn wait<J: Js>(js: J, this: &J::Value, signal: &J::Value, deferred: &Deferred<J>) -> JsResult<J, ()> {
    let state = js.record(&[
        ("settled", js.boolean(false)),
        ("waiters", js.get(this, "waiters")?),
        ("signal", signal.clone()),
        ("resolve", deferred.resolve.clone()),
        ("reject", deferred.reject.clone()),
    ])?;
    let finish = callback_with(js, &state, |js, state, _| settle(js, &state, false))?;
    let abort = callback_with(js, &state, |js, state, _| settle(js, &state, true))?;
    js.set(&state, "finish", &finish)?;
    js.set(&state, "abort", &abort)?;
    js.call(&js.get(&state, "waiters")?, "add", std::slice::from_ref(&finish))?;
    if !js.nullish(signal) {
        js.listen(signal, &abort)?;
    }
    if !js.truthy(&js.call(this, "isRunning", &[])?) {
        js.invoke(&finish, &js.undefined(), &[])?;
    }
    Ok(())
}

fn settle<J: Js>(js: J, state: &J::Value, aborted: bool) -> JsResult<J> {
    if js.truthy(&js.get(state, "settled")?) {
        return Ok(js.undefined());
    }
    js.set(state, "settled", &js.boolean(true))?;
    js.call(&js.get(state, "waiters")?, "delete", &[js.get(state, "finish")?])?;
    let signal = js.get(state, "signal")?;
    if aborted {
        let reason = js.opt_get(&signal, "reason")?;
        return js.invoke(&js.get(state, "reject")?, &js.undefined(), &[reason]);
    }
    if !js.nullish(&signal) {
        js.unlisten(&signal, &js.get(state, "abort")?)?;
    }
    js.invoke(&js.get(state, "resolve")?, &js.undefined(), &[])
}

/// The persistent runtime's lease state, or an equivalent one kept through Rust policy calls.
fn lease<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    hook(js, hooks, "requireAgentRuntime", &[])?;
    let persistent = hook(js, hooks, "getPersistentRustRuntime", &[])?;
    let lease = js.opt_get(&persistent, "RuntimeLeaseState")?;
    if !js.is_undefined(&lease) {
        return js.construct(&lease, &[]);
    }
    let state = js.record(&[("hooks", hooks.clone()), ("state", js.string("open"))])?;
    let methods = ["isOpen", "isSettled", "seal", "settle", "completeIfOpen"];
    let mut fields = Vec::new();
    for method in methods {
        let target = js.record(&[("state", state.clone()), ("method", js.string(method))])?;
        let call = callback_with(js, &target, |js, target, _| {
            let state = js.get(&target, "state")?;
            let input = js.record(&[
                ("method", js.get(&target, "method")?),
                ("state", js.get(&state, "state")?),
            ])?;
            let result = policy(js, &js.get(&state, "hooks")?, ("sessionLease", input), None)?;
            js.set(&state, "state", &js.get(&result, "state")?)?;
            js.get(&result, "value")
        })?;
        fields.push((method, call));
    }
    js.record(&fields)
}
