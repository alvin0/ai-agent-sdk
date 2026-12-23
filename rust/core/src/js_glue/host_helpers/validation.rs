//! Agent mode value checks shared by mode definitions and run options.

use super::super::{Js, JsResult, Type};

fn fail<J: Js>(js: J, class: &'static str, message: J::Value) -> JsResult<J> {
    Err(js.throw(js.construct(&js.global_value(class)?, &[message])?))
}

fn labeled<J: Js>(js: J, label: J::Value, suffix: &str) -> JsResult<J> {
    js.call_static(&js.global_call("String", &[label])?, "concat", &[js.string(suffix)])
}

/// `record(value, label)`: a non-array object.
pub(super) fn record<J: Js>(js: J, value: J::Value, label: J::Value) -> JsResult<J> {
    if js.type_of(&value) != Type::Object || js.is_array(&value)? {
        return fail(js, "Error", labeled(js, label, " must be an object")?);
    }
    Ok(value)
}

/// `requiredString(value, label)`: a string with non-whitespace content.
pub(super) fn required_string<J: Js>(js: J, value: J::Value, label: J::Value) -> JsResult<J> {
    let blank = js.type_of(&value) != Type::String
        || js.numeric(&js.get_static(&js.call_static(&value, "trim", &[])?, "length")?) == Some(0.0);
    if blank {
        return fail(js, "Error", labeled(js, label, " must be a non-empty string")?);
    }
    Ok(value)
}

/// `positiveFinite(value, name)`.
pub(super) fn positive_finite<J: Js>(js: J, value: J::Value, name: J::Value) -> JsResult<J> {
    let valid = js.type_of(&value) == Type::Number
        && js
            .numeric(&value)
            .is_some_and(|number| number.is_finite() && number > 0.0);
    if !valid {
        return fail(
            js,
            "RangeError",
            labeled(js, name, " must be a positive finite number")?,
        );
    }
    Ok(value)
}

fn policy<J: Js>(js: J, hooks: &J::Value, operation: &str, input: J::Value) -> JsResult<J, bool> {
    let valid = js.invoke(
        &js.get_static(hooks, "agentPolicy")?,
        &js.undefined(),
        &[js.string(operation), input],
    )?;
    Ok(js.truthy(&valid))
}

/// `validateAgentModeValue(mode)`.
pub(super) fn mode<J: Js>(js: J, hooks: &J::Value, mode: J::Value) -> JsResult<J> {
    if js.type_of(&mode) != Type::String || !policy(js, hooks, "modeValid", mode.clone())? {
        let quoted = js.call_static(
            &js.string("unsupported agent mode \""),
            "concat",
            &[js.global_call("String", &[mode])?, js.string("\"")],
        )?;
        return fail(js, "RangeError", quoted);
    }
    Ok(js.undefined())
}

/// `validateAgentMaxTurns(maxTurns)`.
pub(super) fn max_turns<J: Js>(js: J, hooks: &J::Value, turns: J::Value) -> JsResult<J> {
    let input = if js.type_of(&turns) == Type::Number || js.equal(&turns, &js.string("auto")) {
        turns
    } else {
        js.null()
    };
    if !policy(js, hooks, "modeMaxTurnsValid", input)? {
        return fail(
            js,
            "RangeError",
            js.string("maxTurns must be a positive safe integer or 'auto'"),
        );
    }
    Ok(js.undefined())
}
