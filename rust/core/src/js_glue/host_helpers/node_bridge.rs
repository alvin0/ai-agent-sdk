//! The node package bridge: node-only packages reach the core runtime's policy and task entry points.

use super::super::{Js, JsResult, Type, callback::callback_with};

fn hook<J: Js>(js: J, hooks: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(hooks, name)?, &js.undefined(), args)
}

/// `{ glue, policy, run }` over the runtime's `nodePolicy`, `nodeTask` and `sdkJsGlue`.
pub(super) fn bridge<J: Js>(js: J, hooks: &J::Value, runtime: J::Value) -> JsResult<J> {
    let state = js.record_static(&[
        ("hooks", hooks.clone()),
        ("nodePolicy", js.get_static(&runtime, "nodePolicy")?),
        ("nodeTask", js.get_static(&runtime, "nodeTask")?),
    ])?;
    let glue = js.get_static(&runtime, "sdkJsGlue")?;
    let policy = callback_with(js, &state, move |js, state, args| {
        let arg = |index: usize| args.get(index).cloned().unwrap_or_else(|| js.undefined());
        let hooks = js.get_static(&state, "hooks")?;
        hook(
            js,
            &hooks,
            "runRustPolicy",
            &[js.get_static(&state, "nodePolicy")?, arg(0), arg(1), arg(2)],
        )
    })?;
    let run = callback_with(js, &state, move |js, state, args| {
        let arg = |index: usize| args.get(index).cloned().unwrap_or_else(|| js.undefined());
        run_task(js, &state, [arg(0), arg(1), arg(2), arg(3)])
    })?;
    js.record_static(&[("glue", glue), ("policy", policy), ("run", run)])
}

fn run_task<J: Js>(js: J, state: &J::Value, [operation, input, options, signal]: [J::Value; 4]) -> JsResult<J> {
    let hooks = js.get_static(state, "hooks")?;
    let host = hook(js, &hooks, "createRustHost", std::slice::from_ref(&options))?;
    let encoded = js.call_static(&js.global_value("JSON")?, "stringify", &[input])?;
    let task = js.invoke(
        &js.get_static(state, "nodeTask")?,
        &js.undefined(),
        &[operation, encoded, js.get_static(&host, "sync")?],
    )?;
    let settings = js.object()?;
    if !js.is_undefined(&signal) {
        js.set_static(&settings, "signal", &signal)?;
        js.set_static(&settings, "settleAfterAbort", &js.boolean(true))?;
    }
    if !js.is_undefined(&js.get_static(&options, "rehydrateError")?) {
        js.set_static(&settings, "rehydrateError", &js.get_static(&options, "rehydrateError")?)?;
    }
    let rehydrate = callback_with(js, &hooks, move |js, hooks, args| {
        rehydrate(js, &hooks, args.first().cloned().unwrap_or_else(|| js.undefined()))
    })?;
    js.set_static(&settings, "rehydrateUnhandledError", &rehydrate)?;
    hook(js, &hooks, "runRustTask", &[task, host, settings])
}

/// Error-shaped records become `AgentSdkError`, `RangeError`, `TypeError` or `Error`.
fn rehydrate<J: Js>(js: J, hooks: &J::Value, error: J::Value) -> JsResult<J> {
    let shaped = js.truthy(&error)
        && js.type_of(&error) == Type::Object
        && js.has(&error, "message")?
        && js.type_of(&js.get_static(&error, "message")?) == Type::String;
    if !shaped {
        return Ok(error);
    }
    let named = |name: &str| -> JsResult<J, bool> {
        Ok(js.has(&error, "name")? && js.equal(&js.get_static(&error, "name")?, &js.string(name)))
    };
    if js.has(&error, "code")? && js.type_of(&js.get_static(&error, "code")?) == Type::String && named("AgentSdkError")?
    {
        let message = js.get_static(&error, "message")?;
        return js.construct(
            &js.get_static(hooks, "AgentSdkError")?,
            &[message, js.get_static(&error, "code")?],
        );
    }
    let class = if named("RangeError")? {
        "RangeError"
    } else if named("TypeError")? {
        "TypeError"
    } else {
        "Error"
    };
    js.construct(&js.global_value(class)?, &[js.get_static(&error, "message")?])
}
