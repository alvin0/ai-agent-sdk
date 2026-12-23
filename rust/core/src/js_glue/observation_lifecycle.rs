//! `glue('observationLifecycle', [kind, [observation, options]], hooks)`: opt-in shutdown or flush
//! triggers for Node (`beforeExit` and signals) and browsers (`visibilitychange`, `pagehide`),
//! admitted by the storage policy and returning an idempotent disposer.

use super::node_observation::runtime_policy;
use super::{Js, JsResult, Type, callback::bind_callback};

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let kind = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let inputs = js.get(&args, "1")?;
    let observation = js.get_static(&inputs, "0")?;
    let options = js.get_static(&inputs, "1")?;
    let options = if js.is_undefined(&options) {
        js.object()?
    } else {
        options
    };
    match kind.as_str() {
        "node" => node(js, hooks, observation, options),
        "browser" => browser(js, hooks, observation, options),
        _ => Err(js.error("TypeError", "Unknown observation lifecycle")),
    }
}

/// Shared trigger state: whether disposed, the pending effect and how a failure is reported.
fn state<J: Js>(
    js: J,
    hooks: J::Value,
    (observation, options): (J::Value, J::Value),
    (method, failure, reset): (&str, &str, bool),
) -> JsResult<J> {
    let state = js.record(&[
        ("hooks", hooks),
        ("observation", observation),
        ("options", options),
        ("method", js.string(method)),
        ("failure", js.string(failure)),
        ("reset", js.boolean(reset)),
        ("disposed", js.boolean(false)),
    ])?;
    js.set(&state, "pending", &js.undefined())?;
    Ok(state)
}

fn borrow<J: Js>(js: J, hooks: &J::Value, name: &J::Value, callback: J::Value) -> JsResult<J> {
    js.call(
        &js.call(hooks, "requireRuntime", &[])?,
        "borrow",
        &[name.clone(), callback],
    )
}

/// Runs the observation's effect once admitted; failures reach the caller's callback, contained.
fn trigger<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let pending = !js.is_undefined(&js.get(state, "pending")?);
    let admit = js.array(&[js.get(state, "disposed")?, js.boolean(pending)])?;
    if !js.truthy(&runtime_policy(js, &hooks, ("storage.admitLifecycle", admit), &[])?) {
        return Ok(js.undefined());
    }
    if let Err(error) = start(js, state, &hooks) {
        let error = js.caught(error)?;
        report(js, state, error)?;
    }
    Ok(js.undefined())
}

fn start<J: Js>(js: J, state: &J::Value, hooks: &J::Value) -> JsResult<J, ()> {
    let effect = bind_callback(js, state, move |[state, _, _]| {
        let method = js.text(&js.get(&state, "method")?).unwrap_or_default();
        js.call(&js.get(&state, "observation")?, &method, &[])
    })?;
    let pending = borrow(js, hooks, &js.get(state, "method")?, effect)?;
    js.set(state, "pending", &pending)?;
    let failed = bind_callback(js, state, move |[state, error, _]| report(js, &state, error))?;
    let caught = js.call(&pending, "catch", &[failed])?;
    if js.truthy(&js.get(state, "reset")?) {
        let reset = bind_callback(js, state, move |[state, _, _]| {
            js.set(&state, "pending", &js.undefined())?;
            Ok(js.undefined())
        })?;
        js.call(&caught, "finally", &[reset])?;
    }
    Ok(())
}

fn report<J: Js>(js: J, state: &J::Value, error: J::Value) -> JsResult<J> {
    let notify = bind_callback(js, state, move |[state, error, _]| {
        let key = js.text(&js.get(&state, "failure")?).unwrap_or_default();
        let options = js.get_static(&state, "options")?;
        let callback = js.opt_get(&options, &key)?;
        js.opt_invoke(&options, callback, &[error])
    })?;
    let bound = js.bind_private(&notify, &[js.undefined(), error])?;
    if let Err(failure) = borrow(js, &js.get(state, "hooks")?, &js.string("lifecycleFailure"), bound) {
        js.caught(failure)?;
    }
    Ok(js.undefined())
}

fn node<J: Js>(js: J, hooks: J::Value, observation: J::Value, options: J::Value) -> JsResult<J> {
    if js.type_of(&js.opt_get(&observation, "shutdown")?) != Type::Function {
        return Err(js.error("TypeError", "Node lifecycle requires observability.shutdown"));
    }
    let target = js.get(&options, "target")?;
    let target = if js.nullish(&target) {
        js.global_value("process")?
    } else {
        target
    };
    let mut events = vec![js.string("beforeExit")];
    let signals = js.get(&options, "signals")?;
    if !js.nullish(&signals) {
        events.extend(js.elements(&js.call(&js.global_value("Array")?, "from", &[signals])?)?);
    }
    let events = js.call(&js.global_value("Object")?, "freeze", &[js.array(&events)?])?;
    js.call(&hooks, "requireRuntime", &[])?;
    let state = state(js, hooks, (observation, options), ("shutdown", "onFailure", false))?;
    let listener = bind_callback(js, &state, move |[state, _, _]| trigger(js, &state))?;
    let bindings = js.record(&[
        ("events", events.clone()),
        ("target", target.clone()),
        ("listener", listener.clone()),
    ])?;
    for event in js.elements(&events)? {
        js.call(&target, "on", &[event, listener.clone()])?;
    }
    js.set(&state, "bindings", &bindings)?;
    bind_callback(js, &state, move |[state, _, _]| {
        if js.truthy(&js.get(&state, "disposed")?) {
            return Ok(js.undefined());
        }
        js.set(&state, "disposed", &js.boolean(true))?;
        let bindings = js.get(&state, "bindings")?;
        let (target, listener) = (js.get(&bindings, "target")?, js.get(&bindings, "listener")?);
        for event in js.elements(&js.get(&bindings, "events")?)? {
            js.call(&target, "off", &[event, listener.clone()])?;
        }
        Ok(js.undefined())
    })
}

fn browser<J: Js>(js: J, hooks: J::Value, observation: J::Value, options: J::Value) -> JsResult<J> {
    if js.type_of(&js.opt_get(&observation, "flush")?) != Type::Function {
        return Err(js.error("TypeError", "browser lifecycle requires observability.flush"));
    }
    let pick = |key: &str, global: &str| -> JsResult<J> {
        let value = js.get(&options, key)?;
        if js.nullish(&value) {
            js.get(&js.global_value("globalThis")?, global)
        } else {
            Ok(value)
        }
    };
    let (document, page) = (pick("document", "document")?, pick("page", "window")?);
    if js.is_undefined(&document) || js.is_undefined(&page) {
        return Err(js.error(
            "TypeError",
            "browser lifecycle requires document and window event targets",
        ));
    }
    js.call(&hooks, "requireRuntime", &[])?;
    let state = state(js, hooks, (observation, options), ("flush", "onFlushFailure", true))?;
    let flush = bind_callback(js, &state, move |[state, _, _]| trigger(js, &state))?;
    js.set(&state, "document", &document)?;
    js.set(&state, "trigger", &flush)?;
    let visibility = bind_callback(js, &state, move |[state, _, _]| {
        let visible = js.get(&js.get(&state, "document")?, "visibilityState")?;
        if js.truthy(&runtime_policy(
            js,
            &js.get(&state, "hooks")?,
            ("browser.visibility", visible),
            &[],
        )?) {
            trigger(js, &state)?;
        }
        Ok(js.undefined())
    })?;
    js.call(
        &document,
        "addEventListener",
        &[js.string("visibilitychange"), visibility.clone()],
    )?;
    js.call(&page, "addEventListener", &[js.string("pagehide"), flush.clone()])?;
    let bindings = js.record(&[
        ("document", document),
        ("page", page),
        ("visibility", visibility),
        ("flush", flush),
    ])?;
    js.set(&state, "bindings", &bindings)?;
    bind_callback(js, &state, move |[state, _, _]| dispose_browser(js, &state))
}

fn dispose_browser<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    if js.truthy(&js.get(state, "disposed")?) {
        return Ok(js.undefined());
    }
    js.set(state, "disposed", &js.boolean(true))?;
    let bindings = js.get(state, "bindings")?;
    let visibility = [js.string("visibilitychange"), js.get(&bindings, "visibility")?];
    js.call(&js.get(&bindings, "document")?, "removeEventListener", &visibility)?;
    js.call(
        &js.get(&bindings, "page")?,
        "removeEventListener",
        &[js.string("pagehide"), js.get(&bindings, "flush")?],
    )?;
    Ok(js.undefined())
}
