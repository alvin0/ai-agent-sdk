use crate::js_glue::{Js, JsResult, Type};

pub(super) fn failure<J: Js>(js: J, hooks: &J::Value, error: J::Value) -> JsResult<J> {
    let normalized = normalize(js, hooks, error, js.string("provider HTTP callback failed"))?;
    let failure = js.get_static(&normalized, "failure")?;
    let code = js.get_static(&failure, "code")?;
    let status = js.get_static(&failure, "status")?;
    let output = js.record_static(&[("code", code)])?;
    if !js.is_undefined(&status) {
        js.define(&output, "status", &status)?;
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
        Some("TypeError") => js.new_instance("TypeError", &[js.get_static(&value, "message")?]),
        Some("Error") => js.new_instance("Error", &[js.get_static(&value, "message")?]),
        _ => Ok(value),
    }
}

pub(super) fn rehydrate<J: Js>(js: J, hooks: &J::Value, fault: &J::Value, resolve: &J::Value) -> JsResult<J> {
    let resolved = js.invoke(resolve, &js.undefined(), &[js.get_static(fault, "cause")?])?;
    resolved_fault(js, hooks, fault, resolved)
}

/// The error of the attempt, inside the error of the request. Applications read this chain of causes.
pub(super) fn resolved_fault<J: Js>(js: J, hooks: &J::Value, fault: &J::Value, resolved: J::Value) -> JsResult<J> {
    let attempt = attempt_fault(js, hooks, fault, resolved)?;
    if !js.truthy(&js.get_static(fault, "attempt")?) {
        return Ok(attempt);
    }
    let options = js.record_static(&[("cause", attempt.clone())])?;
    for key in ["status", "providerRetryAfterMs", "requestId"] {
        let value = js.get(&js.get_static(&attempt, "failure")?, key)?;
        if !js.is_undefined(&value) {
            js.set(&options, key, &value)?;
        }
    }
    let [message, code] = ["message", "code"].map(|key| js.get(&attempt, key));
    js.construct(&js.get_static(hooks, "ModelError")?, &[message?, code?, options])
}

fn attempt_fault<J: Js>(js: J, hooks: &J::Value, fault: &J::Value, resolved: J::Value) -> JsResult<J> {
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
    let constructor = js.get_static(hooks, "ModelError")?;
    let supplied = js.get_static(fault, "supplied")?;
    let inner = if js.is_undefined(&supplied) { fault } else { &supplied };
    let error = construct(js, &constructor, inner, &original)?;
    let code = js.get_static(fault, "code")?;
    if js.equal(&code, &js.string("ABORTED"))
        || (js.equal(&code, &js.string("TIMEOUT"))
            && js.equal(&js.opt_get(&original, "name")?, &js.string("TimeoutError")))
    {
        return Ok(error);
    }
    construct(js, &constructor, fault, &error)
}

fn construct<J: Js>(js: J, constructor: &J::Value, fault: &J::Value, original: &J::Value) -> JsResult<J> {
    let options = js.object()?;
    if !js.is_undefined(original) {
        js.set_static(&options, "cause", original)?;
    }
    for key in ["status", "providerRetryAfterMs", "requestId"] {
        let value = js.get(fault, key)?;
        if !js.is_undefined(&value) {
            js.set(&options, key, &value)?;
        }
    }
    js.construct(
        constructor,
        &[js.get_static(fault, "message")?, js.get_static(fault, "code")?, options],
    )
}
