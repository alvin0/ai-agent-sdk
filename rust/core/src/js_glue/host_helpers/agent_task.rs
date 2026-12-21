//! Agent tasks: one Rust task over named host callbacks, with error records rehydrated.

use super::super::{Js, JsResult, Type};

fn hook<J: Js>(js: J, hooks: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(hooks, name)?, &js.undefined(), args)
}

/// `agentTask(operation, input, callbacks, signal, settleAfterAbort, bridge)`.
pub(super) fn run<J: Js>(
    js: J,
    hooks: &J::Value,
    [operation, input, callbacks, signal, settle, bridge]: [J::Value; 6],
) -> JsResult<J> {
    let runtime = hook(js, hooks, "requireAgentRuntime", &[])?;
    if js.type_of(&js.get(&runtime, "agentTask")?) != Type::Function {
        return Err(js.error(
            "Error",
            "The @alvin0/ai-agent-sdk-core package requires the Rust runtime",
        ));
    }
    let entries = js.call(&js.global_value("Object")?, "entries", &[callbacks])?;
    let host_options = js.record(&[
        ("callbacks", js.new_instance("Map", &[entries])?),
        ("unrefTimers", js.get(&bridge, "unrefTimers")?),
    ])?;
    let host = hook(js, hooks, "createRustHost", &[host_options])?;
    let encoded = js.call(&js.global_value("JSON")?, "stringify", &[input])?;
    let task = js.call(
        &runtime,
        "agentTask",
        &[operation.clone(), encoded, js.get(&host, "sync")?],
    )?;
    let settings = js.object()?;
    if !js.is_undefined(&signal) {
        js.set(&settings, "signal", &signal)?;
    }
    js.set(&settings, "settleAfterAbort", &settle)?;
    js.set(
        &settings,
        "opaqueErrors",
        &js.call(&operation, "startsWith", &[js.string("turn")])?,
    )?;
    js.spread(&settings, bridge)?;
    let rehydrate = js.function(move |[value, _, _]| rehydrate(js, value))?;
    js.set(&settings, "rehydrateUnhandledError", &rehydrate)?;
    hook(js, hooks, "runRustTask", &[task, host, settings])
}

fn rehydrate<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    let shaped = js.type_of(&value) == Type::Object
        && js.has(&value, "name")?
        && js.has(&value, "message")?
        && js.type_of(&js.get(&value, "message")?) == Type::String;
    if !shaped {
        return Ok(value);
    }
    for class in ["RangeError", "TypeError"] {
        if js.equal(&js.get(&value, "name")?, &js.string(class)) {
            return js.construct(&js.global_value(class)?, &[js.get(&value, "message")?]);
        }
    }
    let error = js.construct(&js.global_value("Error")?, &[js.get(&value, "message")?])?;
    if !js.has(&value, "code")? {
        return Ok(error);
    }
    let code = js.get(&value, "code")?;
    let code = if js.nullish(&code) { js.undefined() } else { code };
    js.call(
        &js.global_value("Object")?,
        "assign",
        &[error, js.record(&[("code", code)])?],
    )
}
