use super::{capture_effects_with, scalar, to_host};
use crate::js_glue::{Js, JsResult, Type};
use serde_json::{Value, json};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let command = js.get(args, "0")?;
    let input = js.get(args, "1")?;
    let fault = js.get(args, "2")?;
    match js.text(&command).as_deref() {
        Some("items") => items(js, input, fault),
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

fn input_error<J: Js>(js: J, fault: &J::Value, index: Option<&J::Value>, tag: u8) -> JsResult<J> {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "Array.from supplies an unsigned item index"
    )]
    let position = index.and_then(|value| js.numeric(value)).map(|i| i as usize);
    let json =
        crate::embedding::validation::input_issue(tag, position).map_err(|e| js.error("Error", &e.to_string()))?;
    Err(js.throw(js.invoke(fault, &js.undefined(), &[js.parse(js.string(&json))?])?))
}

fn items<J: Js>(js: J, values: J::Value, fault: J::Value) -> JsResult<J> {
    if !js.is_array(&values)? {
        return input_error(js, &fault, None, 0);
    }
    let capture = js.function(move |[value, index, _]| {
        let part = |text| js.record_static(&[("type", js.string("text")), ("text", text)]);
        let parts = if js.type_of(&value) == Type::String {
            js.array(&[part(value)?])?
        } else if js.is_array(&value)? {
            capture_parts(js, &value, &fault, &index)?
        } else {
            return input_error(js, &fault, Some(&index), 3);
        };
        js.record_static(&[("index", index), ("contentParts", parts)])
    })?;
    js.call_static(&js.global_value("Array")?, "from", &[values, capture])
}

fn capture_parts<J: Js>(js: J, value: &J::Value, fault: &J::Value, index: &J::Value) -> JsResult<J> {
    let part = |text| js.record_static(&[("type", js.string("text")), ("text", text)]);
    let mut parts = Vec::new();
    crate::js_glue::iterable::for_each(js, value, |item| {
        if js.type_of(&item) != Type::Object
            || !js.equal(&js.get_static(&item, "type")?, &js.string("text"))
            || js.type_of(&js.get_static(&item, "text")?) != Type::String
        {
            return input_error(js, fault, Some(index), 4).map(drop);
        }
        parts.push(js.freeze_object(part(js.get_static(&item, "text")?)?)?);
        Ok(())
    })?;
    js.freeze_object(js.array(&parts)?)
}
