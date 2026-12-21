use super::super::values::{descriptor, entries, freeze, is_array, json_value, plain_prototype, policy};
use crate::js_glue::{Js, JsResult, Type};
use serde_json::{Value, json};
use std::collections::HashMap;

pub(in crate::js_glue::provider) fn headers<J: Js>(
    js: J,
    action: &str,
    [input, source, state]: [J::Value; 3],
    hooks: &J::Value,
) -> JsResult<J> {
    if action == "sensitiveHeader" {
        let value = policy((js, hooks), "sensitiveName", &json!([js.text(&input)]), |_, _| {
            Ok(Value::Null)
        })?;
        return Ok(js.boolean(value == true));
    }
    let mut captured = js.get_object_static(&state, "layers")?;
    if js.is_undefined(&captured) {
        captured = js.new_instance("WeakSet", &[])?;
        js.set_static(&state, "layers", &captured)?;
    }
    let mut host = HeaderValues {
        js,
        captured,
        values: Slots(Vec::new()),
        keys: HashMap::new(),
    };
    match action {
        "captureHeaderLayer" => {
            let input = json!([host.values.put(input)]);
            let result = policy((js, hooks), "captureHeaders", &input, |kind, payload| {
                host.effect(kind, &payload)
            })?;
            host.layer(
                result.get("layer").unwrap_or(&Value::Null),
                result.get("headers").unwrap_or(&Value::Null),
            )
        }
        "mergeHeaderLayers" => merge(js, hooks, &mut host, &input),
        _ => {
            let result = policy(
                (js, hooks),
                "configuredHeaders",
                &Value::Null,
                |kind, payload| match kind {
                    "prepare" => {
                        js.invoke(&input, &js.undefined(), &[])?;
                        Ok(Value::Null)
                    }
                    "source" => {
                        let args = super::super::values::js_value(js, &payload)?;
                        host.layer_ref(js.invoke(&source, &js.undefined(), &js.elements(&args)?)?)
                    }
                    _ => host.effect(kind, &payload),
                },
            )?;
            let mut layers = Vec::new();
            for row in result.as_array().into_iter().flatten() {
                layers.push(host.layer(row.get(0).unwrap_or(&Value::Null), row.get(1).unwrap_or(&Value::Null))?);
            }
            js.array(&layers)
        }
    }
}

fn merge<J: Js>(js: J, hooks: &J::Value, host: &mut HeaderValues<J>, input: &J::Value) -> JsResult<J> {
    let mut layers = Vec::new();
    for layer in js.elements(input)? {
        layers.push(host.layer_ref(layer)?);
    }
    let result = policy((js, hooks), "mergeHeaders", &json!([layers]), |kind, payload| {
        host.effect(kind, &payload)
    })?;
    let headers = host.record(result.get("headers").unwrap_or(&Value::Null))?;
    let sensitive = freeze(
        js,
        super::super::values::js_value(js, result.get("sensitiveHeaderNames").unwrap_or(&Value::Null))?,
    )?;
    freeze(
        js,
        js.record_static(&[("headers", headers), ("sensitiveHeaderNames", sensitive)])?,
    )
}

// Header policy only returns the value slots it has been given. Identity
// deduplication would allocate and consult a JS Map for every header.
struct Slots<V>(Vec<V>);
impl<V: Clone> Slots<V> {
    fn put(&mut self, value: V) -> Value {
        let index = self.0.len();
        self.0.push(value);
        json!(index)
    }
    fn get(&self, id: &Value) -> Option<V> {
        self.0.get(usize::try_from(id.as_u64()?).ok()?).cloned()
    }
}

struct HeaderValues<J: Js> {
    js: J,
    captured: J::Value,
    values: Slots<J::Value>,
    keys: HashMap<u64, Vec<J::Value>>,
}

impl<J: Js> HeaderValues<J> {
    fn value(&self, id: &Value) -> JsResult<J> {
        self.values
            .get(id)
            .ok_or_else(|| self.js.error("TypeError", "Unknown HTTP header slot"))
    }

    fn effect(&mut self, kind: &str, input: &Value) -> JsResult<J, Value> {
        let js = self.js;
        match kind {
            "layer" => {
                let value = self.value(input)?;
                Ok(json!({
                    "layer": json_value(js, js.get_static(&value, "layer")?)?,
                    "headers": self.values.put(js.get_static(&value, "headers")?),
                }))
            }
            "headerKeys" => self.read_keys(input),
            "headerValue" => self.read_value(input),
            _ => Err(js.error("TypeError", "Unknown header layer effect")),
        }
    }

    fn read_keys(&mut self, id: &Value) -> JsResult<J, Value> {
        let js = self.js;
        let value = self.value(id)?;
        if js.type_of(&value) != Type::Object || is_array(js, &value)? {
            return Ok(json!("record"));
        }
        if !plain_prototype(js, &value)? {
            return Ok(json!("plain"));
        }
        let own = js.call(&js.global_value("Reflect")?, "ownKeys", &[value])?;
        let names = js.elements(&own)?;
        let keys = names
            .iter()
            .enumerate()
            .map(|(index, key)| {
                if js.type_of(key) == Type::String {
                    json!(index.to_string())
                } else {
                    Value::Null
                }
            })
            .collect();
        self.keys.insert(id.as_u64().unwrap_or_default(), names);
        Ok(Value::Array(keys))
    }

    fn read_value(&mut self, input: &Value) -> JsResult<J, Value> {
        let js = self.js;
        let id = input.get(0).unwrap_or(&Value::Null);
        let index = input
            .get(1)
            .and_then(Value::as_str)
            .and_then(|value| value.parse::<usize>().ok());
        let Some(key) = id
            .as_u64()
            .and_then(|id| self.keys.get(&id))
            .and_then(|keys| keys.get(index?))
        else {
            return Err(js.error("TypeError", "Missing captured HTTP header name"));
        };
        let desc = descriptor(js, &self.value(id)?, key.clone())?;
        if js.is_undefined(&desc) || !js.has(&desc, "value")? {
            return Ok(Value::Null);
        }
        let value = js.get_static(&desc, "value")?;
        let name = js.call_static(key, "toLowerCase", &[])?;
        let mut entry = json!({
            "name": js.text(&name),
            "handle": self.values.put(value.clone()),
        });
        if let Some(text) = js.text(&value)
            && !text.contains(['\r', '\n', '\0'])
            && let Some(fields) = entry.as_object_mut()
        {
            fields.insert("length".into(), json!(text.encode_utf16().count()));
        }
        Ok(entry)
    }

    fn layer_ref(&mut self, layer: J::Value) -> JsResult<J, Value> {
        let js = self.js;
        if !js.truthy(&js.call_static(&self.captured, "has", std::slice::from_ref(&layer))?) {
            return Ok(self.values.put(layer));
        }
        self.captured_layer(&layer)
    }

    fn captured_layer(&mut self, layer: &J::Value) -> JsResult<J, Value> {
        let js = self.js;
        let label = js.get_static(layer, "layer")?;
        let mut pairs = Vec::new();
        for pair in entries(js, js.get_static(layer, "headers")?)? {
            pairs.push(json!([
                js.text(&js.get_static(&pair, "0")?),
                self.values.put(js.get_static(&pair, "1")?)
            ]));
        }
        Ok(json!({ "layer": js.text(&label), "captured": pairs }))
    }

    fn record(&self, headers: &Value) -> JsResult<J> {
        let js = self.js;
        // No inherited setters on a null-prototype header dictionary.
        let target = js.call_static(&js.global_value("Object")?, "create", &[js.null()])?;
        for (key, value) in headers.as_object().into_iter().flatten() {
            js.set(&target, key, &self.value(value)?)?;
        }
        freeze(js, target)
    }

    fn layer(&self, layer: &Value, headers: &Value) -> JsResult<J> {
        let js = self.js;
        let layer = js.string(layer.as_str().unwrap_or_default());
        let output = freeze(
            js,
            js.record_static(&[("layer", layer), ("headers", self.record(headers)?)])?,
        )?;
        js.call_static(&self.captured, "add", std::slice::from_ref(&output))?;
        Ok(output)
    }
}
