//! Sampling a confined execution's process tree and ending it on a breached limit.
//!
//! This is a monitor, not a quota: a spike between two samples is noticed
//! afterwards, so the enforcement level reported for it is `monitor`.

use super::{
    Js, JsResult, freeze,
    node_facades::policy,
    node_process::{exited, platform_or_host, process_table, terminate},
};
use crate::js_glue::{
    Type,
    callback::callback_with,
    promise::{Deferred, promise},
};

pub(super) fn dispatch<J: Js>(js: J, method: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let arg = |index| js.get(args, index);
    match method {
        "nodeResourceEnforcement" => {
            let limited = js.truthy(&js.call(hooks, "hasResourceLimits", &[arg("0")?])?);
            Ok(js.string(if limited { "monitor" } else { "none" }))
        }
        "nodeSampleTree" => {
            let platform = platform_or_host(js, hooks, arg("1")?)?;
            sample_tree(js, hooks, arg("0")?, platform)
        }
        "nodeCpuTime" => {
            let value = arg("0")?;
            if js.nullish(&value) {
                let kind = if js.is_undefined(&value) { "undefined" } else { "null" };
                return Err(js.error(
                    "TypeError",
                    &format!("Cannot read properties of {kind} (reading 'includes')"),
                ));
            }
            if js.type_of(&value) != Type::String {
                return Err(js.error("TypeError", "value.includes is not a function"));
            }
            policy(js, "node.cpuTime", vec![value])
        }
        _ => supervise(js, hooks, arg("0")?, arg("1")?),
    }
}

fn sample_tree<J: Js>(js: J, hooks: &J::Value, root: J::Value, platform: J::Value) -> JsResult<J> {
    let table = process_table(js, hooks, [platform, root.clone(), js.boolean(true)])?;
    policy(js, "node.sample", vec![table, root])
}

fn supervise<J: Js>(js: J, hooks: &J::Value, child: J::Value, options: J::Value) -> JsResult<J> {
    let options = if js.is_undefined(&options) {
        js.object()?
    } else {
        options
    };
    let started = js.call(&js.global_value("Date")?, "now", &[])?;
    let platform = js.get(&options, "platform")?;
    let platform = if js.nullish(&platform) {
        js.get(&js.get(hooks, "process")?, "platform")?
    } else {
        platform
    };
    let Deferred {
        promise: done,
        resolve,
        reject,
    } = Deferred::new(js)?;
    let state = js.record(&[
        ("hooks", hooks.clone()),
        ("child", child),
        ("options", options),
        ("platform", platform),
        ("started", started),
        ("resolve", resolve),
        ("stopped", js.boolean(false)),
    ])?;
    // One listener serves both exit events and `stop()`: each only ends watching.
    let stop = callback_with(js, &state, |js, state, _| {
        finish(js, &state)?;
        Ok(js.undefined())
    })?;
    if let Err(error) = watch(js, &state, stop.clone()) {
        let reason = js.caught(error)?;
        js.invoke(&reject, &js.undefined(), &[reason])?;
    }
    freeze(js, js.record(&[("done", done), ("stop", stop)])?)
}

fn watch<J: Js>(js: J, state: &J::Value, listener: J::Value) -> JsResult<J, ()> {
    let child = js.get(state, "child")?;
    js.set(state, "listener", &listener)?;
    for event in ["exit", "close"] {
        js.call(&child, "once", &[js.string(event), listener.clone()])?;
    }
    if exited(js, &child)? {
        finish(js, state)?;
        return Ok(());
    }
    let facts = js.record(&[("alive", js.boolean(true)), ("pid", js.get(&child, "pid")?)])?;
    let interval = policy(js, "node.supervision", vec![js.get(state, "options")?, facts])?;
    if js.type_of(&interval) == Type::Null {
        // Nothing to watch for; still resolve when the execution ends.
        return Ok(());
    }
    let tick = callback_with(js, state, |js, state, _| {
        tick(js, &state)?;
        Ok(js.undefined())
    })?;
    let timer = js.global_call("setInterval", &[tick, interval])?;
    js.set(state, "timer", &timer)?;
    if !js.nullish(&js.get(&timer, "unref")?) {
        js.call(&timer, "unref", &[])?;
    }
    Ok(())
}

fn usage<J: Js>(js: J, state: &J::Value, sample: J::Value) -> JsResult<J> {
    let facts = js.record(&[
        ("history", js.get(state, "history")?),
        ("started", js.get(state, "started")?),
        ("now", js.call(&js.global_value("Date")?, "now", &[])?),
    ])?;
    policy(js, "node.usage", vec![facts, sample])
}

fn tick<J: Js>(js: J, state: &J::Value) -> JsResult<J, ()> {
    let hooks = js.get(state, "hooks")?;
    let pid = js.get(&js.get(state, "child")?, "pid")?;
    let pid = if js.nullish(&pid) { js.number(0.0) } else { pid };
    let sample = sample_tree(js, &hooks, pid, js.get(state, "platform")?)?;
    let history = usage(js, state, sample)?;
    js.set(state, "history", &history)?;
    let breach = js.call(&hooks, "breachedLimit", &[history, js.get(state, "options")?])?;
    js.set(state, "breach", &breach)?;
    if !js.is_undefined(&breach) {
        finish(js, state)?;
    }
    Ok(())
}

/// End watching once; a breach also tears the execution down before resolving.
fn finish<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let state = state.clone();
    promise(js, |scope| async move {
        if js.truthy(&js.get(&state, "stopped")?) {
            return Ok(js.undefined());
        }
        js.set(&state, "stopped", &js.boolean(true))?;
        let timer = js.get(&state, "timer")?;
        if !js.is_undefined(&timer) {
            js.global_call("clearInterval", &[timer])?;
        }
        let child = js.get(&state, "child")?;
        let listener = js.get(&state, "listener")?;
        for event in ["exit", "close"] {
            js.call(&child, "off", &[js.string(event), listener.clone()])?;
        }
        let breach = js.get(&state, "breach")?;
        if !js.is_undefined(&breach) {
            let options = js.record(&[("platform", js.get(&state, "platform")?)])?;
            scope
                .wait_result(terminate(js, js.get(&state, "hooks")?, child, options))
                .await?;
        }
        let result = js.object()?;
        js.spread(&result, usage(js, &state, js.undefined())?)?;
        js.set(&result, "terminated", &js.boolean(!js.is_undefined(&breach)))?;
        if !js.is_undefined(&breach) {
            js.set(&result, "breach", &breach)?;
        }
        js.invoke(&js.get(&state, "resolve")?, &js.undefined(), &[freeze(js, result)?])?;
        Ok(js.undefined())
    })
}
