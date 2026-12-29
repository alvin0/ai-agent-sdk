use super::{capture_effects_with, scalar, to_host};
use crate::js_glue::{Js, JsResult, Type};
use serde_json::{Value, json};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let command = js.get(args, "0")?;
    let input = js.get(args, "1")?;
    let fault = js.get(args, "2")?;
    match js.text(&command).as_deref() {
        Some("identifier") => {
            let field = scalar(js, js.get(args, "3")?)?;
            let value = policy(
                (js, &fault),
                "embeddingIdentifier",
                &json!({"value":scalar(js, input)?, "field":field}),
                |_, _| Ok(Value::Null),
            )?;
            to_host(js, &value)
        }
        Some("fallback") => fallback(js, &fault, &input),
        _ => Err(js.error("TypeError", "Unknown embedding input operation")),
    }
}

pub(super) fn policy<J: Js>(
    (js, fault): (J, &J::Value),
    name: &str,
    input: &Value,
    effect: impl FnMut(&str, Value) -> JsResult<J, Value>,
) -> JsResult<J, Value> {
    capture_effects_with::<J>(
        |host| crate::composition::dispatch(name, input, host),
        effect,
        |value| match to_host(js, value).and_then(|value| js.invoke(fault, &js.undefined(), &[value])) {
            Ok(error) => js.throw(error),
            Err(error) => error,
        },
    )
}

fn iterator<J: Js>(js: J, source: &J::Value) -> JsResult<J> {
    let symbol = js.iterator_key(false)?;
    let method = js.call_static(&js.global_value("Reflect")?, "get", &[source.clone(), symbol])?;
    js.invoke(&method, source, &[])
}

fn fallback<J: Js>(js: J, fault: &J::Value, input: &J::Value) -> JsResult<J> {
    let mut entries = js.undefined();
    let mut entry = js.undefined();
    let identity = policy((js, fault), "embeddingFallback", &Value::Null, |kind, _| match kind {
        "compatibilityIdentity" => {
            let value = js.get(input, "compatibilityIdentity")?;
            if js.is_undefined(&value) {
                Ok(Value::Null)
            } else {
                let value = scalar(js, js.get(input, "compatibilityIdentity")?)?;
                Ok(if value.is_null() { Value::Bool(false) } else { value })
            }
        }
        "fallback" => {
            let value = js.get(input, "fallback")?;
            if js.is_undefined(&value) {
                return Ok(Value::Null);
            }
            if !js.is_array(&value)? || js.equal(&js.get(&value, "length")?, &js.number(0.0)) {
                return Ok(Value::Bool(false));
            }
            entries = iterator(js, &value)?;
            Ok(Value::Bool(true))
        }
        "next" => {
            let next = js.call_static(&entries, "next", &[])?;
            if js.truthy(&js.get_static(&next, "done")?) {
                return Ok(Value::Null);
            }
            entry = js.get_static(&next, "value")?;
            Ok(Value::Bool(js.type_of(&entry) == Type::Object))
        }
        "model" => scalar(js, js.get_static(&entry, "model")?),
        _ => scalar(js, js.get_static(&entry, "compatibilityIdentity")?),
    })?;
    if identity.is_null() {
        Ok(js.undefined())
    } else {
        to_host(js, &identity)
    }
}
