//! Value inspection effects for the leaf error policy and the observation error policy.

use super::super::{Js, JsResult, Type, callback::bind_callback};
use super::{handles, object_like, put, putter, scalar, take, type_name};

use super::super::leaf_effect;
use serde_json::json;

/// Keep option reads demand driven. In particular, a bad status must fail
/// before a later retry delay or request-id getter is evaluated.
pub(super) fn model_error<J: Js>(js: J, [message, code, options]: [J::Value; 3]) -> JsResult<J> {
    let mut fields = Vec::with_capacity(5);
    let mut push = |field, value| {
        let (number, nonempty) = match field {
            "status" | "providerRetryAfterMs" => (js.numeric(&value), false),
            _ => (None, js.string_units(&value).is_some_and(|n| n > 0.)),
        };
        if let Some(message) = crate::leaf::errors::field_error(field, number, nonempty) {
            return Err(js.error("Error", &message));
        }
        fields.push((field, value));
        Ok(())
    };
    push("message", message)?;
    push("code", code)?;
    if !js.nullish(&options) {
        for key in ["status", "providerRetryAfterMs", "requestId"] {
            let value = js.get_static(&options, key)?;
            if !js.is_undefined(&value) {
                push(key, value)?;
            }
        }
    }
    js.record_static(&fields)
}

pub(in crate::js_glue) fn error_policy<J: Js>(
    js: J,
    hooks: &J::Value,
    [operation, value, sdk_error]: [J::Value; 3],
) -> JsResult<J> {
    let operation = js.text(&operation).unwrap_or_default();
    if operation == "modelFailure" {
        return model_failure(js, hooks, value, sdk_error);
    }
    let handles = handles(js)?;
    let root = leaf_effect::encode(js, put(js, &handles, value)?)?;
    let state = js.record_static(&[("handles", handles), ("sdkError", sdk_error)])?;
    let result = leaf_effect::leaf(js, &operation, &root, |kind, payload| {
        let result = error_effect(js, &state, kind, leaf_effect::decode(js, &payload)?)?;
        leaf_effect::encode(js, result)
    })?;
    leaf_effect::decode(js, &result)
}

// Failure admission has a bounded, synchronous read set. Only the root and
// the carried snapshot can be inspected, and the policy never tests identity.
// Only the carried record is plain data. Never serialize the error itself:
// it may have a cause, stack getter or a custom serialization hook.
fn carried_fields<J: Js>(js: J, hooks: &J::Value, value: &J::Value) -> JsResult<J, Option<serde_json::Value>> {
    let snapshot = js.opt_get_static(hooks, "snapshotPlain")?;
    if js.type_of(&snapshot) != Type::Function {
        return Ok(None);
    }
    let raw = match js.invoke(&snapshot, &js.undefined(), std::slice::from_ref(value)) {
        Ok(raw) => raw,
        Err(error) => {
            js.caught(error)?;
            return Ok(None);
        }
    };
    Ok(js
        .text(&raw)
        .and_then(|s| serde_json::from_str(&crate::js_json_utf16::encode(&s)).ok()))
}

fn model_failure<J: Js>(js: J, hooks: &J::Value, value: J::Value, sdk_error: J::Value) -> JsResult<J> {
    let mut packet = None::<serde_json::Value>;
    let mut refs = vec![value];
    let result = leaf_effect::leaf(js, "modelFailure", &json!(0), |kind, payload| {
        let index = if kind == "own" {
            payload.get(0).unwrap_or(&serde_json::Value::Null)
        } else {
            &payload
        };
        let current = refs
            .get(index.as_u64().and_then(|v| usize::try_from(v).ok()).unwrap_or_default())
            .ok_or_else(|| js.error("Error", "Missing model failure reference"))?;
        match kind {
            "own" => {
                let name = payload.get(1).and_then(serde_json::Value::as_str).unwrap_or_default();
                if index.as_u64() == Some(1)
                    && let Some(fields) = &packet
                {
                    return Ok(fields.get(name).map_or(serde_json::Value::Null, |v| json!({"value":v})));
                }
                let key = js.string(name);
                Ok(match own_data(js, current, key)? {
                    Data::Invalid => json!({"invalid":true}),
                    Data::Missing => json!(null),
                    Data::Field(v) if object_like(js, &v) => {
                        refs.push(v);
                        json!({"ref":refs.len()-1})
                    }
                    Data::Field(v) => json!({"value":leaf_effect::encode(js,scalar(js,v))?}),
                })
            }
            "isError" => Ok(json!(js.is_instance(current, &js.global_value("Error")?)?)),
            "isSdkError" => Ok(json!(js.is_instance(current, &sdk_error)?)),
            "record" => {
                let record = object_like(js, current) && !js.is_array(current)?;
                if record {
                    packet = carried_fields(js, hooks, current)?;
                }
                Ok(json!(record))
            }
            "string" => leaf_effect::encode(js, js.global_call("String", std::slice::from_ref(current))?),
            _ => Err(js.error("Error", "Unknown failure read")),
        }
    })?;
    leaf_effect::decode(js, &result)
}

fn error_effect<J: Js>(js: J, state: &J::Value, kind: &str, payload: J::Value) -> JsResult<J> {
    let handles = js.get_static(state, "handles")?;
    if kind == "own" {
        return own_field(js, &handles, &payload);
    }
    let current = take(js, &handles, &payload)?;
    match kind {
        "isError" | "errorType" => Ok(js.boolean(js.is_instance(&current, &js.global_value("Error")?)?)),
        "isSdkError" => Ok(js.boolean(js.is_instance(&current, &js.get_static(state, "sdkError")?)?)),
        "string" => js.global_call("String", &[current]),
        "record" => Ok(js.boolean(object_like(js, &current) && !js.is_array(&current)?)),
        "errorMessage" => {
            let message = js.get_static(&current, "message")?;
            let text = if js.equal(&message, &js.string("")) {
                js.get_static(&current, "name")?
            } else {
                js.get_static(&current, "message")?
            };
            js.global_call("String", &[text])
        }
        "errorMembers" => {
            let aggregate = js.global_value("AggregateError")?;
            if !js.is_instance(&current, &aggregate)?
                || !js
                    .numeric(&js.get_static(&js.get_static(&current, "errors")?, "length")?)
                    .is_some_and(|length| length > 0.0)
            {
                return js.array(&[]);
            }
            js.call_static(&js.get_static(&current, "errors")?, "map", &[putter(js, &handles)?])
        }
        "errorCause" => {
            if js.is_undefined(&js.get_static(&current, "cause")?)
                || js.type_of(&js.get_static(&current, "cause")?) == Type::Null
            {
                return Ok(js.null());
            }
            put(js, &handles, js.get_static(&current, "cause")?)
        }
        "unknownMessage" => unknown_message(js, current),
        _ => Err(js.error("Error", &format!("Unknown Core error effect '{kind}'"))),
    }
}

/// An own data property: `{ ref }` for objects, `{ value }` for scalars, `{ invalid }` for accessors.
fn own_field<J: Js>(js: J, handles: &J::Value, payload: &J::Value) -> JsResult<J> {
    let source = take(js, handles, &js.get_static(payload, "0")?)?;
    match own_data(js, &source, js.get_static(payload, "1")?)? {
        Data::Invalid => js.record_static(&[("invalid", js.boolean(true))]),
        Data::Missing => Ok(js.null()),
        Data::Field(v) if object_like(js, &v) => js.record_static(&[("ref", put(js, handles, v)?)]),
        Data::Field(v) => js.record_static(&[("value", scalar(js, v))]),
    }
}

enum Data<V> {
    Missing,
    Invalid,
    Field(V),
}

fn own_data<J: Js>(js: J, source: &J::Value, field: J::Value) -> JsResult<J, Data<J::Value>> {
    if !object_like(js, source) {
        return Ok(Data::Missing);
    }
    let read = (|| {
        let descriptor = js.descriptor(source, &field)?;
        if js.is_undefined(&descriptor) {
            return Ok(Data::Missing);
        }
        if !js.has(&descriptor, "value")? {
            return Ok(Data::Invalid);
        }
        let value = js.get_static(&descriptor, "value")?;
        Ok(if js.is_undefined(&value) {
            Data::Missing
        } else {
            Data::Field(value)
        })
    })();
    match read {
        Ok(data) => Ok(data),
        Err(error) => {
            js.caught(error)?;
            Ok(Data::Invalid)
        }
    }
}

/// An own string `message`, or `String(value)`.
fn unknown_message<J: Js>(js: J, current: J::Value) -> JsResult<J> {
    if js.type_of(&current) == Type::Object {
        let descriptor = js.descriptor(&current, &js.string("message"))?;
        if !js.is_undefined(&descriptor)
            && js.has(&descriptor, "value")?
            && js.type_of(&js.get_static(&descriptor, "value")?) == Type::String
        {
            return js.get_static(&descriptor, "value");
        }
    }
    js.global_call("String", &[current])
}

/// `Reflect.get`, or the own data value; any fault reads as `undefined`.
fn read<J: Js>(js: J, value: J::Value, key: J::Value, own: bool) -> JsResult<J> {
    let result = if own {
        js.descriptor(&value, &key)
            .and_then(|descriptor| js.opt_get_static(&descriptor, "value"))
    } else {
        js.call_static(&js.global_value("Reflect")?, "get", &[value, key])
    };
    match result {
        Ok(value) => Ok(value),
        Err(error) => {
            js.caught(error)?;
            Ok(js.undefined())
        }
    }
}

/// `String(value)`, or a placeholder when rendering throws.
fn render<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    match js.global_call("String", &[value]) {
        Ok(text) => Ok(text),
        Err(error) => {
            js.caught(error)?;
            Ok(js.string("<unrenderable value>"))
        }
    }
}

fn is_error<J: Js>(js: J, value: &J::Value) -> JsResult<J, bool> {
    let check = (|| {
        if js.is_instance(value, &js.global_value("Error")?)? {
            return Ok(true);
        }
        let prototype = js.get_static(&js.global_value("Object")?, "prototype")?;
        let tag = js.call_static(
            &js.get_static(&prototype, "toString")?,
            "call",
            std::slice::from_ref(value),
        )?;
        Ok(js.equal(&tag, &js.string("[object Error]")))
    })();
    match check {
        Ok(found) => Ok(found),
        Err(error) => {
            js.caught(error)?;
            Ok(false)
        }
    }
}

/// `observationPolicy('safeErrorFromHost', ...)` with effects that never let a hostile value throw.
pub(super) fn safe_error<J: Js>(js: J, hooks: &J::Value, value: J::Value, include_stack: &J::Value) -> JsResult<J> {
    let handles = handles(js)?;
    let input = js.record_static(&[
        ("source", put(js, &handles, value)?),
        ("stack", js.boolean(js.truthy(include_stack))),
    ])?;
    let state = js.record_static(&[("handles", handles), ("hooks", hooks.clone())])?;
    let effect = bind_callback(js, &state, move |[state, kind, data]| {
        safe_effect(js, &state, &js.text(&kind).unwrap_or_default(), data)
    })?;
    js.call_static(
        hooks,
        "observationPolicy",
        &[js.string("safeErrorFromHost"), input, effect],
    )
}

fn safe_effect<J: Js>(js: J, state: &J::Value, kind: &str, data: J::Value) -> JsResult<J> {
    let handles = js.get_static(state, "handles")?;
    if matches!(kind, "own" | "read" | "render") {
        let source = take(js, &handles, &js.get_static(&data, "0")?)?;
        let field = read(js, source, js.get_static(&data, "1")?, kind == "own")?;
        if kind == "render" {
            return render(js, field);
        }
        return Ok(
            if matches!(js.type_of(&field), Type::String | Type::Number | Type::Boolean) {
                field
            } else {
                js.null()
            },
        );
    }
    let current = take(js, &handles, &data)?;
    match kind {
        "type" => Ok(js.string(type_name(js, &current)?)),
        "string" => render(js, current),
        "isError" => Ok(js.boolean(is_error(js, &current)?)),
        "cause" => {
            let cause = read(js, current, js.string("cause"), false)?;
            if js.nullish(&cause) {
                Ok(js.null())
            } else {
                put(js, &handles, cause)
            }
        }
        "code" => {
            let code = read(js, current, js.string("code"), true)?;
            if js.is_undefined(&code) {
                return Ok(js.null());
            }
            Ok(if js.type_of(&code) == Type::String {
                code
            } else {
                js.boolean(false)
            })
        }
        "diagnosticCode" => js.call_static(&js.get_static(state, "hooks")?, "diagnosticErrorCode", &[current]),
        _ => Err(js.error("Error", &format!("Unknown Core error observation effect '{kind}'"))),
    }
}
