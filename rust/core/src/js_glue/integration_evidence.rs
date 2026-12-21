//! Integration evidence on `sdk.log` fields: the schema marker and the
//! policy's required and optional keys, read as own data properties only.

use super::{Js, JsResult, Type};

const INVALID: &str = "Invalid integration evidence";

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let value = js.get_static(args, "1")?;
    let hooks = js.get_static(args, "2")?;
    match operation.as_str() {
        "validate" => validate(js, &hooks, value),
        "event" => Ok(js.boolean(matches!(event(js, &hooks, &value), Ok(true)))),
        _ => Err(js.error("TypeError", "Unknown integration evidence operation")),
    }
}

/// Only scalar values reach the policy; host objects read as `false`.
fn scalar<J: Js>(js: J, value: J::Value) -> J::Value {
    match js.type_of(&value) {
        Type::Undefined | Type::Null | Type::String | Type::Boolean => value,
        Type::Number if js.numeric(&value).is_some_and(f64::is_finite) => value,
        _ => js.boolean(false),
    }
}

fn descriptor<J: Js>(js: J, target: &J::Value, key: &str) -> JsResult<J> {
    js.call(
        &js.global_value("Object")?,
        "getOwnPropertyDescriptor",
        &[target.clone(), js.string(key)],
    )
}

fn validate<J: Js>(js: J, hooks: &J::Value, fields: J::Value) -> JsResult<J> {
    let read_hooks = hooks.clone();
    let effect = js.function(move |[kind, key, _]| {
        let kind = js.text(&kind).unwrap_or_default();
        if kind == "marker" {
            return marker(js, &fields);
        }
        field(js, (&read_hooks, &fields), &kind, key).map_err(|_| js.error("TypeError", INVALID))
    })?;
    js.call(
        hooks,
        "compositionPolicy",
        &[js.string("integrationEvidence"), js.null(), effect],
    )
}

fn marker<J: Js>(js: J, fields: &J::Value) -> JsResult<J> {
    let marker = descriptor(js, fields, "integrationSchemaVersion")?;
    if js.is_undefined(&marker) {
        return Ok(js.null());
    }
    if !js.has(&marker, "value")? {
        return Ok(js.boolean(false));
    }
    let value = scalar(js, js.get_static(&marker, "value")?);
    Ok(if js.nullish(&value) { js.boolean(false) } else { value })
}

fn field<J: Js>(js: J, (hooks, fields): (&J::Value, &J::Value), kind: &str, key: J::Value) -> JsResult<J> {
    let object = js.call(hooks, "objectValue", std::slice::from_ref(fields))?;
    let optional = kind == "optional";
    let value = js.call(hooks, "ownData", &[object, key, js.boolean(!optional)])?;
    if !optional {
        return Ok(scalar(js, value));
    }
    if js.is_undefined(&value) {
        return js.array(&[]);
    }
    js.array(&[scalar(js, value)])
}

fn event<J: Js>(js: J, hooks: &J::Value, event: &J::Value) -> JsResult<J, bool> {
    if js.text(&js.get_static(event, "name")?).as_deref() != Some("sdk.log") {
        return Ok(false);
    }
    let fields = descriptor(js, &js.get_static(event, "data")?, "fields")?;
    if js.is_undefined(&fields) || !js.has(&fields, "value")? {
        return Ok(false);
    }
    Ok(js.truthy(&validate(js, hooks, js.get_static(&fields, "value")?)?))
}
