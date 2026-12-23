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
    if js.type_of(&js.get_static(&runtime, "agentTask")?) != Type::Function {
        return Err(js.error(
            "Error",
            "The @alvin0/ai-agent-sdk-core package requires the Rust runtime",
        ));
    }
    let entries = js.call_static(&js.global_value("Object")?, "entries", &[callbacks])?;
    let host_options = js.record_static(&[
        ("callbacks", js.new_instance("Map", &[entries])?),
        ("unrefTimers", js.get_static(&bridge, "unrefTimers")?),
    ])?;
    let host = hook(js, hooks, "createRustHost", &[host_options])?;
    let encoded = js.call_static(&js.global_value("JSON")?, "stringify", &[input])?;
    let task = js.call_static(
        &runtime,
        "agentTask",
        &[operation.clone(), encoded, js.get_static(&host, "sync")?],
    )?;
    let settings = js.object()?;
    if !js.is_undefined(&signal) {
        js.set_static(&settings, "signal", &signal)?;
    }
    js.set_static(&settings, "settleAfterAbort", &settle)?;
    js.set_static(
        &settings,
        "opaqueErrors",
        &js.call_static(&operation, "startsWith", &[js.string("turn")])?,
    )?;
    js.spread(&settings, bridge)?;
    let rehydrate = js.function(move |[value, _, _]| rehydrate(js, value))?;
    js.set_static(&settings, "rehydrateUnhandledError", &rehydrate)?;
    hook(js, hooks, "runRustTask", &[task, host, settings])
}

fn rehydrate<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    let shaped = js.type_of(&value) == Type::Object
        && js.has(&value, "name")?
        && js.has(&value, "message")?
        && js.type_of(&js.get_static(&value, "message")?) == Type::String;
    if !shaped {
        return Ok(value);
    }
    for class in ["RangeError", "TypeError"] {
        if js.equal(&js.get_static(&value, "name")?, &js.string(class)) {
            return js.construct(&js.global_value(class)?, &[js.get_static(&value, "message")?]);
        }
    }
    let error = js.construct(&js.global_value("Error")?, &[js.get_static(&value, "message")?])?;
    if !js.has(&value, "code")? {
        return Ok(error);
    }
    let code = js.get_static(&value, "code")?;
    let code = if js.nullish(&code) { js.undefined() } else { code };
    js.call_static(
        &js.global_value("Object")?,
        "assign",
        &[error, js.record_static(&[("code", code)])?],
    )
}
