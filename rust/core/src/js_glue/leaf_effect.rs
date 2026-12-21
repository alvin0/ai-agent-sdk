use super::{Js, JsResult, Type};
use crate::{io::bridge::policy::Fault, js_json_utf16};
use serde_json::{Value, json};

pub(super) fn run<J: Js>(
    js: J,
    input: &Value,
    policy: impl FnOnce(&Value, &mut crate::io::bridge::policy::Effect<'_>) -> Result<Value, Fault>,
    mut effect: impl FnMut(&str, Value) -> JsResult<J, Value>,
) -> JsResult<J, Value> {
    let mut errors = Vec::new();
    let result = policy(input, &mut |kind, value| {
        effect(kind, value).map_err(|error| {
            let handle = u32::try_from(errors.len()).ok();
            errors.push(Some(error));
            Fault {
                handle,
                ..Fault::new("Error", "Host effect failed")
            }
        })
    });
    result.map_err(|fault| {
        fault
            .handle
            .and_then(|handle| errors.get_mut(handle as usize))
            .and_then(Option::take)
            .unwrap_or_else(|| js.error(fault.name, &js_json_utf16::decode_with(fault.message, true)))
    })
}

pub(super) fn leaf<J: Js>(
    js: J,
    operation: &str,
    input: &Value,
    effect: impl FnMut(&str, Value) -> JsResult<J, Value>,
) -> JsResult<J, Value> {
    run(
        js,
        input,
        |input, host| crate::leaf::dispatch(operation, input, host),
        effect,
    )
}

pub(super) fn observation<J: Js>(
    js: J,
    operation: &str,
    input: &Value,
    effect: impl FnMut(&str, Value) -> JsResult<J, Value>,
) -> JsResult<J, Value> {
    run(
        js,
        input,
        |input, host| {
            crate::observation::dispatch(operation, input, &mut |kind, value| {
                host(kind, value).map_err(|fault| {
                    let mut error = crate::io::bridge::sync_policy::Fault::new(fault.name, fault.message);
                    error.handle = fault.handle.map(u64::from);
                    error
                })
            })
            .map_err(|fault| Fault {
                handle: fault.handle.and_then(|id| u32::try_from(id).ok()),
                ..Fault::new(fault.kind(), fault.message)
            })
        },
        effect,
    )
}

pub(super) fn encode<J: Js>(js: J, value: J::Value) -> JsResult<J, Value> {
    Ok(match js.type_of(&value) {
        Type::Null | Type::Undefined => Value::Null,
        Type::Boolean => json!(js.truthy(&value)),
        Type::Number => js.numeric(&value).map_or(Value::Null, json_number),
        Type::String => encode_string(js, value)?,
        _ => encode_via_json(js, value)?,
    })
}

fn encode_via_json<J: Js>(js: J, value: J::Value) -> JsResult<J, Value> {
    let json = js.text(&js.stringify(value)?).unwrap_or_default();
    serde_json::from_str(&js_json_utf16::encode(&json)).map_err(|error| js.error("SyntaxError", &error.to_string()))
}

fn encode_string<J: Js>(js: J, value: J::Value) -> JsResult<J, Value> {
    // The bindings can replace unmatched surrogates in a UTF-8 read. Use
    // JSON's lossless escapes when that replacement or the marker is present.
    match js.text(&value) {
        Some(text) if !text.contains(['\u{fffd}', js_json_utf16::MARKER]) => Ok(Value::String(text)),
        _ => encode_via_json(js, value),
    }
}

pub(super) fn json_number(value: f64) -> Value {
    if value.fract() == 0.0
        && value.abs() <= 9_007_199_254_740_991.0
        && let Ok(integer) = value.to_string().parse::<i64>()
    {
        return json!(integer);
    }
    json!(value)
}

pub(super) fn decode<J: Js>(js: J, value: &Value) -> JsResult<J> {
    match value {
        Value::Null => Ok(js.null()),
        Value::Bool(value) => Ok(js.boolean(*value)),
        Value::Number(value) => Ok(js.number(value.as_f64().unwrap_or_default())),
        Value::String(value) if !value.contains(js_json_utf16::MARKER) => Ok(js.string(value)),
        _ => js.parse(js.string(&js_json_utf16::decode_with(value.to_string(), true))),
    }
}

pub(super) fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.freeze_object(value)
}
