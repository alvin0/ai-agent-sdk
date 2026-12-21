use super::{Js, JsResult, Type, handles::Handles, leaf_effect as effect};
use crate::{js_json_utf16::MARKER, leaf::retry::number_fact};
use serde_json::{Value, json};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let action = js.text(&js.get(args, "0")?).unwrap_or_default();
    let source = js.get(args, "1")?;
    let options = js.get(args, "2")?;
    let state = js.get(args, "3")?;
    match action.as_str() {
        "usesDefaultSerializer" => Ok(js.boolean(default_serializer(js, &state)?)),
        "stableDelivery" => {
            let stable = js.get_static(&state, "stable")?;
            let content = js.call_static(&stable, "get", &[source])?;
            Ok(js.boolean(js.equal(&content, &options) && default_serializer(js, &state)?))
        }
        "serializedBytes" => effect::decode(js, &json!(bytes(js, source)?)),
        "sanitizeData" | "sanitizeEvent" | "sanitizeDeliveryEvent" => {
            let content = js.get_static(&options, "content")?;
            let redactors = js.get_static(&options, "redactors")?;
            let mut sanitizer = Sanitizer {
                js,
                options,
                redactors,
                error_record: js.get(args, "4")?,
                handles: Handles::new(js)?,
                path: js.array(&[])?,
            };
            let facts = json!({
                "source": sanitizer.handles.put(source)?,
                "content": effect::encode(js, content.clone())?,
                "redactors": effect::encode(js, js.get_static(&sanitizer.redactors, "length")?)?,
            });
            let result = effect::observation(js, &action, &facts, |kind, value| sanitizer.effect(kind, &value))?;
            let output = effect::decode(js, &result)?;
            if action == "sanitizeData" {
                return deep_freeze(js, output, false);
            }
            if action == "sanitizeDeliveryEvent" {
                let event = freeze_event(js, js.get_static(&output, "event")?)?;
                if js.truthy(&js.get_static(&output, "stable")?) {
                    js.call_static(&js.get_static(&state, "stable")?, "set", &[event.clone(), content])?;
                }
                return Ok(event);
            }
            freeze_event(js, output)
        }
        _ => Err(js.error("TypeError", "Unknown observation privacy operation")),
    }
}

fn bytes<J: Js>(js: J, source: J::Value) -> JsResult<J, usize> {
    let value = js.call_static(&js.global_value("JSON")?, "stringify", &[source])?;
    Ok(js.text(&value).map_or(0, |text| text.len()))
}

fn default_serializer<J: Js>(js: J, state: &J::Value) -> JsResult<J, bool> {
    let stringify = js.get_static(&js.global_value("JSON")?, "stringify")?;
    if !js.equal(&stringify, &js.get_static(state, "stringify")?) {
        return Ok(false);
    }
    for constructor in ["Object", "Array"] {
        if js.has(&js.get_static(&js.global_value(constructor)?, "prototype")?, "toJSON")? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn freeze_event<J: Js>(js: J, event: J::Value) -> JsResult<J> {
    deep_freeze(js, js.get_static(&event, "correlation")?, true)?;
    deep_freeze(js, js.get_static(&event, "data")?, false)?;
    effect::freeze(js, js.get_static(&event, "resource")?)?;
    effect::freeze(js, event)
}

fn deep_freeze<J: Js>(js: J, value: J::Value, null_prototype: bool) -> JsResult<J> {
    if js.type_of(&value) != Type::Object {
        return Ok(value);
    }
    let object = js.global_value("Object")?;
    if null_prototype && !js.is_array(&value)? {
        js.call_static(&object, "setPrototypeOf", &[value.clone(), js.null()])?;
    }
    let children = js.call_static(&object, "values", std::slice::from_ref(&value))?;
    for child in js.elements(&children)? {
        deep_freeze(js, child, null_prototype)?;
    }
    effect::freeze(js, value)
}

struct Sanitizer<J: Js> {
    js: J,
    options: J::Value,
    redactors: J::Value,
    error_record: J::Value,
    handles: Handles<J>,
    path: J::Value,
}

impl<J: Js> Sanitizer<J> {
    fn effect(&mut self, kind: &str, input: &Value) -> JsResult<J, Value> {
        let js = self.js;
        match kind {
            "describe" => self.describe(&self.handles.get(input)),
            "read" | "field" | "readDescribe" | "fieldMetadata" => self.field(kind, input),
            "fields" => {
                let source = self.source(input);
                let keys = input.get(1).and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
                keys.iter()
                    .map(|key| self.describe(&self.safe_read(&source, key)?))
                    .collect()
            }
            "length" => effect::encode(js, js.get_static(&self.handles.get(input), "length")?),
            "keys" => {
                let keys = self.keys(self.handles.get(input));
                match keys {
                    Ok(value) => Ok(value),
                    Err(error) => {
                        let _ = js.caught(error);
                        Ok(Value::Null)
                    }
                }
            }
            "outputKeys" => self.keys(effect::decode(js, input)?),
            "errorRecord" => {
                let result = js.invoke(
                    &self.error_record,
                    &js.undefined(),
                    &[
                        self.handles.get(input),
                        js.get_static(&self.options, "includeErrorStacks")?,
                    ],
                )?;
                self.handles.put(result)
            }
            "redact" => self.redact(input),
            "isoDate" => Ok(json!(iso_date(js, effect::decode(js, input)?)?)),
            "toString" => effect::encode(js, js.global_call("String", &[self.handles.get(input)])?),
            "serializedSize" => Ok(json!(bytes(js, effect::decode(js, input)?)?)),
            _ => Err(js.error("Error", "Unknown observation privacy effect")),
        }
    }

    fn source(&self, input: &Value) -> J::Value {
        self.handles.get(input.get(0).unwrap_or(&Value::Null))
    }

    fn safe_read(&self, source: &J::Value, key: &Value) -> JsResult<J> {
        let js = self.js;
        let result = match key {
            Value::String(key) if !key.contains(MARKER) => js.get(source, key),
            Value::Number(index) => js.get(source, &index.to_string()),
            _ => js.call_static(
                &js.global_value("Reflect")?,
                "get",
                &[source.clone(), effect::decode(js, key)?],
            ),
        };
        match result {
            Ok(value) => Ok(value),
            Err(error) => {
                let _ = js.caught(error);
                Ok(js.undefined())
            }
        }
    }

    fn field(&mut self, kind: &str, input: &Value) -> JsResult<J, Value> {
        let js = self.js;
        let value = self.safe_read(&self.source(input), input.get(1).unwrap_or(&Value::Null))?;
        match kind {
            "read" => self.handles.put(value),
            "field" => self.describe(&value),
            "fieldMetadata" => self.metadata(&value),
            _ => {
                let reference = if js.type_of(&value) == Type::Object {
                    self.handles.put(value.clone())?
                } else {
                    Value::Null
                };
                Ok(json!([reference, self.describe(&value)?]))
            }
        }
    }

    fn keys(&self, value: J::Value) -> JsResult<J, Value> {
        let js = self.js;
        effect::encode(js, js.call_static(&js.global_value("Object")?, "keys", &[value])?)
    }

    fn redact(&mut self, input: &Value) -> JsResult<J, Value> {
        let js = self.js;
        if let Some(path) = input.get(2) {
            self.path = effect::decode(js, path)?;
        }
        let index = input.get(0).and_then(Value::as_u64).unwrap_or_default();
        let redactor = js.get(&self.redactors, &index.to_string())?;
        let text = effect::decode(js, input.get(1).unwrap_or(&Value::Null))?;
        let result = js.call_static(&redactor, "redact", &[text, self.path.clone()])?;
        if js.type_of(&result) == Type::String {
            effect::encode(js, result)
        } else {
            Ok(Value::Null)
        }
    }

    fn describe(&self, value: &J::Value) -> JsResult<J, Value> {
        let js = self.js;
        Ok(match js.type_of(value) {
            Type::Null => json!(["null", null]),
            Type::Number => {
                let number = js.numeric(value).unwrap_or(f64::NAN);
                if number == 0.0 && number.is_sign_negative() {
                    json!(["negativeZero"])
                } else if number.is_finite() {
                    json!(["number", effect::json_number(number)])
                } else {
                    json!(["number", number_fact(number)])
                }
            }
            Type::Boolean => json!(["boolean", js.truthy(value)]),
            Type::String => json!(["string", effect::encode(js, value.clone())?]),
            Type::Object => {
                if js.is_instance(value, &js.global_value("Error")?)? {
                    json!(["error"])
                } else if js.is_array(value)? {
                    json!(["array"])
                } else {
                    json!(["object"])
                }
            }
            _ => json!([kind(js, value)?]),
        })
    }

    fn metadata(&self, value: &J::Value) -> JsResult<J, Value> {
        let js = self.js;
        if let Some(length) = js.string_units(value) {
            return Ok(json!(["string", effect::json_number(length)]));
        }
        if js.is_array(value)? {
            return Ok(json!(["array", effect::encode(js, js.get_static(value, "length")?)?]));
        }
        Ok(json!([kind(js, value)?]))
    }
}

fn kind<J: Js>(js: J, value: &J::Value) -> JsResult<J, &'static str> {
    Ok(match js.type_of(value) {
        Type::Undefined => "undefined",
        Type::Null | Type::Object => "object",
        Type::Number => "number",
        Type::Boolean => "boolean",
        Type::String => "string",
        Type::Function => "function",
        Type::Other => {
            let object = js.global_call("Object", std::slice::from_ref(value))?;
            let tag = js.call_static(&object, "toString", &[])?;
            let tag = js.text(&tag).unwrap_or_default();
            if tag.starts_with("Symbol(") { "symbol" } else { "bigint" }
        }
    })
}

fn iso_date<J: Js>(js: J, value: J::Value) -> JsResult<J, bool> {
    let date = js.global_value("Date")?;
    let parsed = js.call_static(&date, "parse", std::slice::from_ref(&value))?;
    if js.numeric(&parsed).is_none_or(f64::is_nan) {
        return Ok(false);
    }
    let date = js.construct(&date, std::slice::from_ref(&value))?;
    Ok(js.equal(&js.call_static(&date, "toISOString", &[])?, &value))
}
