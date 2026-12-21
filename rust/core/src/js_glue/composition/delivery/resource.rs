use super::{Delivery, Js, JsResult, freeze};
use crate::js_glue::{Type, composition::from_host, handles::Handles};
use serde_json::{Value, json};

pub(super) fn make<J: Js>(host: &Delivery<J>, mut input: J::Value, platform: J::Value) -> JsResult<J> {
    let js = host.js;
    if js.is_undefined(&input) {
        input = js.object()?;
    }
    let mut resource = Resource {
        host,
        platform,
        handles: Handles::new(js)?,
    };
    resource.handles.put(input)?;
    let mut effect = |kind: &str, input: Value| {
        resource.effect(kind, &input).map_err(|error| {
            let _ = js.caught(error);
            Value::Null
        })
    };
    match crate::composition::dispatch("deliveryResource", &Value::Null, &mut effect) {
        Ok(id) => Ok(resource.handles.get(&id)),
        Err(_) => Err(host.invalid()),
    }
}

struct Resource<'a, J: Js> {
    host: &'a Delivery<J>,
    platform: J::Value,
    handles: Handles<J>,
}

impl<J: Js> Resource<'_, J> {
    fn effect(&mut self, kind: &str, input: &Value) -> JsResult<J, Value> {
        let js = self.host.js;
        let field = |index| input.get(index).unwrap_or(&Value::Null);
        match kind {
            "keys" => self.keys(&self.handles.get(field(0)), field(1).as_f64().unwrap_or_default()),
            "read" => {
                let required = field(2).as_bool().unwrap_or_default();
                let value = self.host.call(
                    "ownData",
                    &[
                        self.handles.get(field(0)),
                        js.string(field(1).as_str().unwrap_or_default()),
                        js.boolean(required),
                    ],
                )?;
                if !required && js.is_undefined(&value) {
                    Ok(Value::Null)
                } else {
                    self.handles.put(value)
                }
            }
            "length" => from_host(
                js,
                self.host
                    .call("ownData", &[self.handles.get(input), js.string("length")])?,
            ),
            "describe" => self.describe(input),
            "array" => {
                let items: Vec<_> = input
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|id| self.handles.get(id))
                    .collect();
                self.handles.put(freeze(js, js.array(&items)?)?)
            }
            "object" => self.object(field(0), field(1).as_bool().unwrap_or_default()),
            "size" => from_host(js, self.host.call("bytes", &[self.handles.get(input)])?),
            "publish" => {
                let object = js.record(&[
                    ("sdkName", js.string("ai-agent-sdk")),
                    ("sdkVersion", js.get(&self.host.api, "sdkVersion")?),
                    ("runtime", js.string("unknown")),
                    ("runtimeId", js.call(&self.platform, "randomHex", &[js.number(16.0)])?),
                ])?;
                js.spread(&object, self.handles.get(input))?;
                self.handles.put(freeze(js, object)?)
            }
            _ => Ok(Value::Null),
        }
    }

    fn keys(&self, source: &J::Value, limit: f64) -> JsResult<J, Value> {
        let js = self.host.js;
        if js.type_of(source) != Type::Object || js.is_array(source)? {
            return Ok(Value::Null);
        }
        let object = js.global_value("Object")?;
        let prototype = js.call(&object, "getPrototypeOf", std::slice::from_ref(source))?;
        if !js.nullish(&prototype) && !js.equal(&prototype, &js.get(&object, "prototype")?) {
            return Ok(Value::Null);
        }
        let keys = js.call(&object, "keys", std::slice::from_ref(source))?;
        from_host(js, js.call(&keys, "slice", &[js.number(0.0), js.number(limit + 1.0)])?)
    }

    fn describe(&self, id: &Value) -> JsResult<J, Value> {
        let js = self.host.js;
        let value = self.handles.get(id);
        Ok(match js.type_of(&value) {
            Type::String => json!(["text", from_host(js, value)?]),
            Type::Boolean | Type::Null => json!(["scalar"]),
            Type::Number if js.numeric(&value).is_some_and(f64::is_finite) => json!(["scalar"]),
            Type::Object => json!([if js.is_array(&value)? { "array" } else { "object" }, id]),
            _ => Value::Null,
        })
    }

    fn object(&mut self, fields: &Value, null_prototype: bool) -> JsResult<J, Value> {
        let js = self.host.js;
        let object = js.global_value("Object")?;
        let fields = fields
            .as_array()
            .into_iter()
            .flatten()
            .map(|field| {
                let key = field.get(0).unwrap_or(&Value::Null);
                let id = field.get(1).unwrap_or(&Value::Null);
                js.array(&[super::super::to_host(js, key)?, self.handles.get(id)])
            })
            .collect::<JsResult<J, Vec<_>>>()?;
        let value = js.call(&object, "fromEntries", &[js.array(&fields)?])?;
        if null_prototype {
            js.call(&object, "setPrototypeOf", &[value.clone(), js.null()])?;
        }
        self.handles.put(freeze(js, value)?)
    }
}
