use crate::js_glue::{Js, JsResult, Type};

pub(super) fn failure<J: Js>(js: J, hooks: &J::Value, error: J::Value) -> JsResult<J> {
    let normalized = normalize(js, hooks, error, js.string("provider HTTP callback failed"))?;
    let failure = js.get_static(&normalized, "failure")?;
    let code = js.get_static(&failure, "code")?;
    let status = js.get_static(&failure, "status")?;
    let output = js.record_static(&[("code", code)])?;
    if !js.is_undefined(&status) {
        js.set_static(&output, "status", &status)?;
    }
    Ok(output)
}

fn normalize<J: Js>(js: J, hooks: &J::Value, error: J::Value, message: J::Value) -> JsResult<J> {
    super::http_surface_data::failure(js, error, message, hooks)
}

fn cause<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    if js.type_of(&value) != Type::Object
        || !js.has(&value, "name")?
        || !js.has(&value, "message")?
        || js.type_of(&js.get_static(&value, "message")?) != Type::String
    {
        return Ok(value);
    }
    match js.text(&js.get_static(&value, "name")?).as_deref() {
        Some("TimeoutError") => js.new_instance(
            "DOMException",
            &[js.get_static(&value, "message")?, js.get_static(&value, "name")?],
        ),
        Some("SyntaxError") => js.new_instance("SyntaxError", &[js.get_static(&value, "message")?]),
        Some("Error") => js.new_instance("Error", &[js.get_static(&value, "message")?]),
        _ => Ok(value),
    }
}

pub(super) fn rehydrate<J: Js>(js: J, hooks: &J::Value, fault: &J::Value, resolve: &J::Value) -> JsResult<J> {
    let resolved = js.invoke(resolve, &js.undefined(), &[js.get_static(fault, "cause")?])?;
    resolved_fault(js, hooks, fault, resolved)
}

pub(super) fn resolved_fault<J: Js>(js: J, hooks: &J::Value, fault: &J::Value, resolved: J::Value) -> JsResult<J> {
    if js.truthy(&js.get_static(fault, "normalize")?) {
        return normalize(js, hooks, resolved, js.get_static(fault, "message")?);
    }
    let mut original = if js.equal(&resolved, &js.get_static(fault, "cause")?) {
        cause(js, resolved)?
    } else {
        resolved
    };
    let syntax = js.get_static(fault, "syntaxInput")?;
    if !js.is_undefined(&syntax)
        && let Err(error) = js.parse(js.get_static(fault, "syntaxInput")?)
    {
        original = js.caught(error)?;
    }
    let message = js.get_static(fault, "message")?;
    let code = js.get_static(fault, "code")?;
    let options = js.object()?;
    if !js.is_undefined(&original) {
        js.set_static(&options, "cause", &original)?;
    }
    for key in ["status", "providerRetryAfterMs", "requestId"] {
        if !js.is_undefined(&js.get(fault, key)?) {
            js.set(&options, key, &js.get(fault, key)?)?;
        }
    }
    let constructor = js.get_static(hooks, "ModelError")?;
    let error = js.construct(&constructor, &[message.clone(), code.clone(), options.clone()])?;
    if js.equal(&code, &js.string("ABORTED")) {
        return Ok(error);
    }
    // This exact error has just been validated by the public constructor.
    // Retain both public cause layers. Only the tighter portable envelope
    // bounds can still reject these fields.
    if js.utf8_bytes(&message).is_some_and(|n| n <= 2048.)
        && js.utf8_bytes(&code).is_some_and(|n| n <= 128.)
        && js
            .utf8_bytes(&js.get_static(&options, "requestId")?)
            .is_none_or(|n| n <= 1024.)
    {
        js.set_static(&options, "cause", &error)?;
        return js.construct(&constructor, &[message, code, options]);
    }
    normalize(js, hooks, error, message)
}
