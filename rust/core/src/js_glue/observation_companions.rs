//! The observation-companion bridge: what companion packages read from the
//! model adapter to reach the loaded Rust runtime without importing core.

use super::{Js, JsResult, Type};

const MISSING_RUNTIME: &str = "The observability-node package requires the core Rust runtime";

/// The bridge, or `undefined` when the loaded runtime has no companion support.
pub(super) fn bridge<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let hooks = js.get_static(args, "0")?;
    let runtime = js.call(&hooks, "getRustRuntime", &[])?;
    if js.type_of(&js.opt_get(&runtime, "observationCompanionVersion")?) != Type::Function {
        return Ok(js.undefined());
    }
    let policy = js.get_static(&hooks, "observationPolicy")?;
    let borrow = {
        let policy = policy.clone();
        js.function(move |[name, callback, _]| borrow(js, &policy, name, callback))?
    };
    let journal = {
        let (runtime, hooks) = (runtime.clone(), hooks.clone());
        js.function(move |[options, callbacks, rehydrate]| {
            open_journal(js, (&runtime, &hooks), [options, callbacks, rehydrate])
        })?
    };
    let task = {
        let (runtime, hooks) = (runtime.clone(), hooks.clone());
        js.function5(move |[operation, input, callbacks, signal, rehydrate]| {
            let task = js.call(&runtime, "observationTask", &[operation, js.stringify(input)?])?;
            let host = js.call(&hooks, "createRustHost", &[js.record(&[("callbacks", callbacks)])?])?;
            let options = defined(js, &[("signal", signal), ("rehydrateError", rehydrate)])?;
            js.call(&hooks, "runRustTask", &[task, host, options])
        })?
    };
    let effect = {
        let (runtime, hooks) = (runtime.clone(), hooks.clone());
        js.function(move |[operation, callback, signal]| {
            let task = js.call(&runtime, "callHost", &[operation.clone(), js.string("null")])?;
            let callbacks = js.new_instance("Map", &[])?;
            js.call_static(&callbacks, "set", &[operation, callback])?;
            let host = js.call(&hooks, "createRustHost", &[js.record(&[("callbacks", callbacks)])?])?;
            js.call(
                &hooks,
                "runRustTask",
                &[task, host, defined(js, &[("signal", signal)])?],
            )
        })?
    };
    js.record(&[
        ("glue", js.get_static(&runtime, "sdkJsGlue")?),
        ("callHost", js.get_static(&runtime, "callHost")?),
        ("policy", policy),
        ("borrow", borrow),
        ("journal", journal),
        ("task", task),
        ("effect", effect),
    ])
}

/// A record holding only the defined values.
fn defined<J: Js>(js: J, fields: &[(&'static str, J::Value)]) -> JsResult<J> {
    let record = js.object()?;
    for (key, value) in fields {
        if !js.is_undefined(value) {
            js.set_static(&record, key, value)?;
        }
    }
    Ok(record)
}

/// Run `callback` as the observation policy's storage effect and return its value.
fn borrow<J: Js>(js: J, policy: &J::Value, name: J::Value, callback: J::Value) -> JsResult<J> {
    let state = js.object()?;
    let effect = {
        let state = state.clone();
        js.function(move |_| {
            js.set_static(&state, "result", &js.invoke(&callback, &js.undefined(), &[])?)?;
            Ok(js.undefined())
        })?
    };
    js.invoke(policy, &js.undefined(), &[js.string("storage.effect"), name, effect])?;
    js.get_static(&state, "result")
}

fn open_journal<J: Js>(
    js: J,
    (runtime, hooks): (&J::Value, &J::Value),
    [options, callbacks, rehydrate]: [J::Value; 3],
) -> JsResult<J> {
    let binding = js.get_static(runtime, "RuntimeJournalState")?;
    if js.type_of(&binding) != Type::Function {
        return Err(js.error("Error", MISSING_RUNTIME));
    }
    let state = js.construct(
        &binding,
        &[js.call(&js.global_value("JSON")?, "stringify", &[options])?],
    )?;
    let host = journal_host(js, hooks, callbacks.clone())?;
    let policy = {
        let (state, rehydrate) = (state.clone(), rehydrate.clone());
        js.function(move |[operation, input, _]| journal_policy(js, (&state, &rehydrate), operation, input))?
    };
    let hooks = hooks.clone();
    let task = js.function5(move |[operation, input, signal, scoped, _]| {
        let effects = if js.is_undefined(&scoped) {
            host.clone()
        } else {
            scoped_host(js, &hooks, &callbacks, &scoped)?
        };
        let json = js.call(&js.global_value("JSON")?, "stringify", &[input])?;
        let task = js.call(&state, "task", &[operation, json])?;
        let options = defined(js, &[("signal", signal)])?;
        js.set_static(&options, "rehydrateError", &rehydrate)?;
        js.call(&hooks, "runRustTask", &[task, effects, options])
    })?;
    js.record(&[("policy", policy), ("task", task)])
}

fn journal_host<J: Js>(js: J, hooks: &J::Value, callbacks: J::Value) -> JsResult<J> {
    let options = js.record(&[("callbacks", callbacks), ("unrefTimers", js.boolean(true))])?;
    js.call(hooks, "createRustHost", &[options])
}

/// A host whose callbacks are the journal's, overridden by `scoped`.
fn scoped_host<J: Js>(js: J, hooks: &J::Value, callbacks: &J::Value, scoped: &J::Value) -> JsResult<J> {
    let merged = js.new_instance("Map", std::slice::from_ref(callbacks))?;
    let target = merged.clone();
    let copy = js.function(move |[value, key, _]| js.call(&target, "set", &[key, value]))?;
    js.call(scoped, "forEach", &[copy])?;
    journal_host(js, hooks, merged)
}

/// A synchronous journal policy reply, or the rehydrated error it carries.
fn journal_policy<J: Js>(
    js: J,
    (state, rehydrate): (&J::Value, &J::Value),
    operation: J::Value,
    input: J::Value,
) -> JsResult<J> {
    let json = js.call(&js.global_value("JSON")?, "stringify", &[input])?;
    let reply = js.parse(js.call(state, "policy", &[operation, json])?)?;
    let error = js.get_static(&reply, "error")?;
    if !js.is_undefined(&error) {
        let identity = js.function(move |[value, _, _]| Ok(value))?;
        return Err(js.throw(js.invoke(rehydrate, &js.undefined(), &[error, identity])?));
    }
    js.get_static(&reply, "value")
}
