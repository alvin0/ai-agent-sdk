use super::super::values::{Handles, descriptor, freeze, from_entries, is_array, json_value, plain_prototype, policy};
use crate::js_glue::{Js, JsResult, Type};
use serde_json::{Value, json};

// Most protocol definitions use a plain, finite data record. Validate the
// entire capture here. A proxy, descriptor, alias, non-round-tripping value
// or failed bound check must use the ordered reader for its precise error.
pub(super) fn dialect<J: Js>(js: J, hooks: &J::Value, input: J::Value, limits: Value) -> JsResult<J> {
    let capture = js.opt_get_static(hooks, "snapshotPlain")?;
    if !js.is_undefined(&capture) {
        let packet = js.invoke(&capture, hooks, std::slice::from_ref(&input))?;
        if let Some(text) = js.text(&packet)
            && !text.contains("$serde_json::private::")
            && crate::provider_http::policy::fits_plain(&text, limits.clone())
        {
            return js.call_static(hooks, "materialize", &[js.string(&format!("[{text},true]"))]);
        }
    }
    snapshot(js, hooks, input, limits)
}

pub(super) fn snapshot<J: Js>(js: J, hooks: &J::Value, input: J::Value, limits: Value) -> JsResult<J> {
    let mut host = Snapshot {
        js,
        values: Handles::new(js)?,
    };
    let input = host.values.put(input)?;
    let result = policy(
        (js, hooks),
        "snapshotJson",
        &json!([input, limits, true]),
        |kind, payload| host.effect(kind, &payload),
    )?;
    Ok(host.values.get(&result))
}

struct Snapshot<J: Js> {
    js: J,
    values: Handles<J>,
}

impl<J: Js> Snapshot<J> {
    fn effect(&mut self, kind: &str, input: &Value) -> JsResult<J, Value> {
        let js = self.js;
        let slot = |index| input.get(index).unwrap_or(&Value::Null);
        match kind {
            "kind" => Ok(json!(self.kind(&self.values.get(input))?)),
            "arrayLength" => {
                let length = self.own(input, js.string("length"))?;
                let safe = js.call(
                    &js.global_value("Number")?,
                    "isSafeInteger",
                    std::slice::from_ref(&length),
                )?;
                Ok(if js.truthy(&safe) {
                    json_value(js, length)?
                } else {
                    Value::Null
                })
            }
            "arrayItem" => {
                let value = self.own(slot(0), js.string(&slot(1).to_string()))?;
                self.values.put(value)
            }
            "objectItem" => {
                let value = self.own(slot(0), self.values.get(slot(1)))?;
                self.values.put(value)
            }
            "children" => self.children(slot(0), slot(1) == true, slot(2)),
            "fields" => self.fields(input),
            "freezeArray" => {
                let values = input.as_array().into_iter().flatten().map(|item| self.values.get(item));
                self.values.put(freeze(js, js.array(&values.collect::<Vec<_>>())?)?)
            }
            "freezeObject" => self.freeze_object(input),
            "encodedBytes" => self.encoded(js.stringify(self.values.get(input))?),
            _ => Err(js.error("TypeError", "Unknown JSON snapshot effect")),
        }
    }

    fn own(&self, id: &Value, key: J::Value) -> JsResult<J> {
        let js = self.js;
        let desc = descriptor(js, &self.values.get(id), key)?;
        if js.is_undefined(&desc) {
            return Err(js.error("TypeError", "JSON arrays must not be sparse"));
        }
        if !js.has(&desc, "value")? {
            return Err(js.error("TypeError", "JSON data must not use accessors"));
        }
        js.get_static(&desc, "value")
    }

    fn kind(&self, value: &J::Value) -> JsResult<J, &'static str> {
        let js = self.js;
        Ok(match js.type_of(value) {
            Type::Null | Type::Boolean | Type::String => "primitive",
            Type::Number if js.numeric(value).is_some_and(f64::is_finite) => "primitive",
            Type::Number => "invalid-number",
            Type::Object if is_array(js, value)? => "array",
            Type::Object if plain_prototype(js, value)? => "object",
            Type::Object => "non-plain",
            _ => "unsupported",
        })
    }

    fn children(&mut self, parent: &Value, array: bool, keys: &Value) -> JsResult<J, Value> {
        let mut rows = Vec::new();
        for key in keys.as_array().into_iter().flatten() {
            let key = if array {
                self.js.string(&key.to_string())
            } else {
                self.values.get(key)
            };
            let value = self.own(parent, key)?;
            let kind = self.kind(&value)?;
            rows.push(json!([self.values.put(value)?, kind]));
            // A container can fail validation before any later descriptor is read.
            if kind != "primitive" {
                break;
            }
        }
        Ok(Value::Array(rows))
    }

    fn fields(&mut self, input: &Value) -> JsResult<J, Value> {
        let js = self.js;
        let keys = js.call(&js.global_value("Reflect")?, "ownKeys", &[self.values.get(input)])?;
        let mut fields = Vec::new();
        for key in js.elements(&keys)? {
            if js.type_of(&key) == Type::String {
                let bytes = self.encoded(key.clone())?;
                fields.push(json!([self.values.put(key)?, bytes]));
            } else {
                fields.push(Value::Null);
            }
        }
        Ok(Value::Array(fields))
    }

    fn freeze_object(&mut self, input: &Value) -> JsResult<J, Value> {
        let js = self.js;
        let mut entries = Vec::new();
        for pair in input.as_array().into_iter().flatten() {
            entries.push(js.array(&[
                self.values.get(pair.get(0).unwrap_or(&Value::Null)),
                self.values.get(pair.get(1).unwrap_or(&Value::Null)),
            ])?);
        }
        let object = js.global_value("Object")?;
        let result = js.call_static(&object, "create", &[js.null()])?;
        js.call_static(&object, "assign", &[result.clone(), from_entries(js, &entries)?])?;
        self.values.put(freeze(js, result)?)
    }

    fn encoded(&self, value: J::Value) -> JsResult<J, Value> {
        if let Some(bytes) = self.js.utf8_bytes(&value) {
            return json_value(self.js, self.js.number(bytes));
        }
        let encoder = self.js.new_instance("TextEncoder", &[])?;
        let bytes = self.js.call_static(&encoder, "encode", &[value])?;
        json_value(self.js, self.js.get_static(&bytes, "byteLength")?)
    }
}
