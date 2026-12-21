//! Team collaboration board plumbing: JSON commands and changes against the Rust board binding,
//! the member and gate callbacks a change runs, and fault rehydration.

use super::super::{
    Js, JsResult, Type,
    callback::bind_callback,
    promise::{Scope, promise},
};
use super::hook;

/// A policy fault as the matching JavaScript error; other values pass through.
pub(super) fn rehydrate<J: Js>(js: J, hooks: &J::Value, error: J::Value) -> JsResult<J> {
    if js.type_of(&error) != Type::Object || !js.has(&error, "message")? {
        return Ok(error);
    }
    let message = js.get(&error, "message")?;
    let code = js.get(&error, "code")?;
    if !js.is_undefined(&code) {
        return js.construct(&js.get(hooks, "AgentSdkError")?, &[message, code]);
    }
    let class = if js.text(&js.get(&error, "name")?).as_deref() == Some("TypeError") {
        "TypeError"
    } else {
        "Error"
    };
    js.new_instance(class, &[message])
}

pub(super) fn command<J: Js>(js: J, hooks: &J::Value, [state, operation, input]: [J::Value; 3]) -> JsResult<J> {
    let reply = js.call(&state, "apply", &[operation, js.stringify(input)?])?;
    let result = js.call(&js.global_value("JSON")?, "parse", &[reply])?;
    if js.has(&result, "Err")? {
        return Err(js.throw(rehydrate(js, hooks, js.get(&result, "Err")?)?));
    }
    hook(js, hooks, "deepFreeze", &[js.get(&result, "Ok")?])
}

pub(super) fn configure<J: Js>(js: J, hooks: &J::Value, state: J::Value, options: &J::Value) -> JsResult<J> {
    let facts = js.object()?;
    for key in ["maxTasks", "maxTaskBytes", "maxBoardBytes"] {
        let value = js.get(options, key)?;
        let fact = if js.nullish(&value) {
            js.null()
        } else {
            let number = hook(js, hooks, "numberFact", &[value])?;
            if js.nullish(&number) { js.boolean(false) } else { number }
        };
        js.set(&facts, key, &fact)?;
    }
    command(js, hooks, [state, js.string("configure"), facts])?;
    Ok(js.undefined())
}

pub(super) fn change<J: Js>(js: J, hooks: &J::Value, [state, input, callbacks, signal]: [J::Value; 4]) -> JsResult<J> {
    let task = js.call(&state, "change", &[js.stringify(input)?])?;
    let host = hook(js, hooks, "createRustHost", &[js.record(&[("callbacks", callbacks)])?])?;
    let rehydrate = bind_callback(js, hooks, move |[hooks, error, _]| rehydrate(js, &hooks, error))?;
    let options = js.record(&[
        ("signal", signal),
        ("settleAfterAbort", js.boolean(true)),
        ("opaqueErrors", js.boolean(true)),
        ("rehydrateUnhandledError", rehydrate),
    ])?;
    let pending = hook(js, hooks, "runRustTask", &[task, host, options])?;
    let freeze = js.get(hooks, "deepFreeze")?;
    js.call(&pending, "then", &[freeze])
}

/// The board change's callbacks: begin after the previous change, gate and publish.
pub(super) fn callbacks<J: Js>(js: J, hooks: &J::Value, values: [J::Value; 5]) -> JsResult<J> {
    let [host, actor, signal, previous, replace] = values;
    let state = js.record(&[
        ("hooks", hooks.clone()),
        ("host", host),
        ("actor", actor),
        ("signal", signal),
        ("previous", previous),
        ("replace", replace),
    ])?;
    let begin = bind_callback(js, &state, move |[state, _, _]| {
        promise(js, move |scope| async move {
            scope.wait_result(js.get(&state, "previous")).await?;
            assert_member(js, &state)
        })
    })?;
    let approve = bind_callback(js, &state, move |[state, raw, _]| {
        promise(js, move |scope| approve(js, scope, state, raw))
    })?;
    let changed = bind_callback(js, &state, move |[state, raw, _]| {
        let snapshot = hook(js, &js.get(&state, "hooks")?, "deepFreeze", &[js.get(&raw, "after")?])?;
        let replaced = js.invoke(
            &js.get(&state, "replace")?,
            &js.undefined(),
            std::slice::from_ref(&snapshot),
        )?;
        let args = [replaced, snapshot, js.get(&state, "actor")?, js.get(&raw, "change")?];
        js.call(&js.get(&state, "host")?, "changed", &args)?;
        Ok(js.undefined())
    })?;
    let mut entries = Vec::new();
    for (name, callback) in [
        ("board.begin", begin),
        ("board.approve", approve),
        ("board.changed", changed),
    ] {
        entries.push(js.array(&[js.string(name), callback])?);
    }
    js.new_instance("Map", &[js.array(&entries)?])
}

fn assert_member<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    js.call(&js.get(state, "signal")?, "throwIfAborted", &[])?;
    js.call(&js.get(state, "host")?, "assertMember", &[js.get(state, "actor")?])?;
    Ok(js.undefined())
}

async fn approve<J: Js>(js: J, scope: Scope<J>, state: J::Value, raw: J::Value) -> JsResult<J> {
    let args = [
        js.get(&state, "actor")?,
        js.get(&raw, "operation")?,
        js.get(&raw, "task")?,
        js.get(&state, "signal")?,
    ];
    let gate = js.opt_call(&js.get(&state, "host")?, "beforeChange", &args)?;
    if !js.is_undefined(&gate) {
        scope.wait_result(Ok(gate)).await?;
    }
    assert_member(js, &state)
}
