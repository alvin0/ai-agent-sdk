//! Error fact validation and assignment for SDK error constructors, and the per-kind operation
//! status rollup for run accounting.

use super::super::{Js, JsResult, Type, callback::bind_callback};

const STATUS_WIDTH: f64 = 6.0;
const STATUS_FIELDS: [&str; 6] = ["total", "success", "error", "aborted", "rejected", "unknown"];

/// `leafPolicy(operation, { message, code }, field => fact)` over the declared option fields.
pub(super) fn validate<J: Js>(
    js: J,
    hooks: &J::Value,
    [operation, message, code, options, fields]: [J::Value; 5],
) -> JsResult<J> {
    let text_or_null = |value: J::Value| {
        if js.type_of(&value) == Type::String {
            value
        } else {
            js.null()
        }
    };
    let input = js.record_static(&[("message", text_or_null(message)), ("code", text_or_null(code))])?;
    let state = js.record_static(&[("options", options), ("fields", fields)])?;
    let effect = bind_callback(js, &state, move |[state, field, _]| fact(js, &state, field))?;
    js.call_static(hooks, "leafPolicy", &[operation, input, effect])?;
    Ok(js.undefined())
}

fn fact<J: Js>(js: J, state: &J::Value, field: J::Value) -> JsResult<J> {
    let name = js.text(&field).unwrap_or_default();
    let options = js.get_static(state, "options")?;
    let value = if js.nullish(&options) {
        js.undefined()
    } else {
        js.get(&options, &name)?
    };
    if js.is_undefined(&value) {
        return Ok(js.null());
    }
    let kind = js.get(&js.get_static(state, "fields")?, &name)?;
    match js.text(&kind).as_deref() {
        Some("indexes") if js.type_of(&kind) == Type::String => {
            if !js.is_array(&value)? {
                return Ok(js.boolean(false));
            }
            let dense = js.call_static(&value, "filter", &[js.function(move |[_, _, _]| Ok(js.boolean(true)))?])?;
            let numbers = js.function(move |[item, _, _]| {
                Ok(if js.type_of(&item) == Type::Number {
                    item
                } else {
                    js.null()
                })
            })?;
            js.call_static(&dense, "map", &[numbers])
        }
        Some("limit") if js.type_of(&kind) == Type::String => {
            let finite = js.type_of(&value) == Type::Number && js.numeric(&value).is_some_and(f64::is_finite);
            Ok(if finite { value } else { js.boolean(false) })
        }
        Some("text") if js.type_of(&kind) == Type::String => Ok(if js.type_of(&value) == Type::String {
            value
        } else {
            js.boolean(false)
        }),
        _ => Err(js.error("Error", &format!("Unknown error fact '{name}'"))),
    }
}

/// Copies each declared option onto the error; index lists are copied and frozen.
pub(super) fn assign<J: Js>(js: J, [target, options, fields]: [J::Value; 3]) -> JsResult<J> {
    let object = js.global_value("Object")?;
    let keys = js.call_static(&object, "keys", std::slice::from_ref(&fields))?;
    for key in js.elements(&keys)? {
        let name = js.text(&key).unwrap_or_default();
        if js.nullish(&options) || js.is_undefined(&js.get(&options, &name)?) {
            continue;
        }
        let indexes = js.equal(&js.get(&fields, &name)?, &js.string("indexes"));
        let mut value = js.get(&options, &name)?;
        if indexes {
            let array = js.global_value("Array")?;
            value = js.call_static(&object, "freeze", &[js.call_static(&array, "from", &[value])?])?;
        }
        let patch = js.object()?;
        js.set(&patch, &name, &value)?;
        js.call_static(&object, "assign", &[target.clone(), patch])?;
    }
    Ok(js.undefined())
}

/// Per-kind status counts: each operation, model call and provider attempt becomes one row.
pub(super) fn operation_counts<J: Js>(
    js: J,
    hooks: &J::Value,
    operations: J::Value,
    model_calls: J::Value,
) -> JsResult<J> {
    let runtime = js.call_static(hooks, "requireAgentRuntime", &[])?;
    let kinds = js.get_static(hooks, "OPERATION_KINDS")?;
    let row = |kind: J::Value, status: J::Value| -> JsResult<J> {
        let index = js
            .numeric(&js.call_static(&kinds, "indexOf", &[kind])?)
            .unwrap_or(f64::NAN);
        let slot = match js.text(&status).as_deref() {
            Some("success") => 1.0,
            Some("error") => 2.0,
            Some("aborted") => 3.0,
            Some("rejected") => 4.0,
            Some("unknown") => 5.0,
            _ => f64::NAN,
        };
        Ok(js.number(index * STATUS_WIDTH + slot))
    };
    let array = js.global_value("Array")?;
    let mut rows = Vec::new();
    for operation in js.elements(&js.call_static(&array, "from", &[operations])?)? {
        let kind = js.get_static(&operation, "kind")?;
        let status = js.get_static(&operation, "status")?;
        rows.push(row(
            kind,
            if js.nullish(&status) {
                js.string("unknown")
            } else {
                status
            },
        )?);
    }
    for report in js.elements(&js.call_static(&array, "from", &[model_calls])?)? {
        rows.push(row(js.string("model-call"), js.get_static(&report, "status")?)?);
        for attempt in js.elements(&js.call_static(&array, "from", &[js.get_static(&report, "attempts")?])?)? {
            rows.push(row(js.string("provider-attempt"), js.get_static(&attempt, "status")?)?);
        }
    }
    let bytes = js.call_static(&js.global_value("Uint8Array")?, "from", &[js.array(&rows)?])?;
    let counts = js.call_static(&runtime, "operationStatusRollup", &[bytes])?;
    decode(js, &kinds, &counts)
}

fn decode<J: Js>(js: J, kinds: &J::Value, counts: &J::Value) -> JsResult<J> {
    let kind_list = js.elements(kinds)?;
    let length = js.numeric(&js.get_static(counts, "length")?).unwrap_or(f64::NAN);
    let expected = js.numeric(&js.get_static(kinds, "length")?).unwrap_or(f64::NAN) * STATUS_WIDTH;
    if length != expected {
        return Err(js.error("Error", "Invalid operation rollup width"));
    }
    let result = js.object()?;
    let mut offset = 0.0;
    for kind in kind_list {
        let entry = js.object()?;
        let mut slot = offset;
        for field in STATUS_FIELDS {
            js.set(&entry, field, &js.get(counts, &slot.to_string())?)?;
            slot += 1.0;
        }
        js.set(&result, &js.text(&kind).unwrap_or_default(), &entry)?;
        offset += STATUS_WIDTH;
    }
    Ok(result)
}
