use super::super::super::{request_slots::Slots, values::policy};
use super::{Adapter, Js, JsResult, Type};
use serde_json::Value;

impl<J: Js> Adapter<'_, J> {
    pub(super) fn path(&self, request: &J::Value) -> JsResult<J> {
        let js = self.js;
        let mut handles = Slots::new(js);
        let result = policy(
            (js, self.hooks),
            "requestPath",
            &Value::Null,
            |kind, payload| match kind {
                "base" => {
                    let path = js.get(&self.options, "path")?;
                    let path = if js.nullish(&path) {
                        self.protocol("endpointPath", request)?
                    } else {
                        path
                    };
                    Ok(handles.put(path))
                }
                "query" => {
                    let query = if payload == "route" {
                        js.get(&self.options, "query")?
                    } else {
                        js.get(&js.get(request, "connection")?, "queryOverrides")?
                    };
                    Ok(handles.optional(query))
                }
                "append" => {
                    let [path, query] = pair(&payload);
                    let value = js.call(self.hooks, "appendQuery", &[handles.get(path), handles.get(query)])?;
                    Ok(handles.put(value))
                }
                _ => Err(js.error("TypeError", "Unknown request path effect")),
            },
        )?;
        Ok(handles.get(&result))
    }

    pub(super) fn encoded_body(&self, request: &J::Value) -> JsResult<J> {
        let js = self.js;
        let protocol = js.get(&self.options, "protocol")?;
        let serializer =
            super::super::marker_value(js, &js.get(&protocol, "serialize")?, super::super::BODY_SERIALIZER)?;
        if js.type_of(&serializer) != Type::Function || !js.is_undefined(&js.get(&self.options, "transformRequest")?) {
            return Ok(js.undefined());
        }
        for layer in ["route", "model", "agent"] {
            if !js.nullish(&self.body_layer(request, &Value::String(layer.into()))?) {
                return Ok(js.undefined());
            }
        }
        js.invoke(&serializer, &protocol, &[request.clone(), self.dialect.clone()])
    }

    pub(super) fn body(&self, request: &J::Value) -> JsResult<J> {
        let js = self.js;
        let mut handles = Slots::new(js);
        let result = policy(
            (js, self.hooks),
            "requestBody",
            &Value::Null,
            |kind, payload| match kind {
                "serialize" => Ok(handles.put(self.protocol("serialize", request)?)),
                "layer" => Ok(handles.optional(self.body_layer(request, &payload)?)),
                "merge" => {
                    let [body, layer] = pair(&payload);
                    let value = js.call(self.hooks, "mergeRequestBody", &[handles.get(body), handles.get(layer)])?;
                    Ok(handles.put(value))
                }
                "transform" => Ok(handles.put(self.transform(request, handles.get(&payload))?)),
                _ => Err(js.error("TypeError", "Unknown request body effect")),
            },
        )?;
        Ok(handles.get(&result))
    }

    fn protocol(&self, method: &str, request: &J::Value) -> JsResult<J> {
        self.js.call(
            &self.js.get(&self.options, "protocol")?,
            method,
            &[request.clone(), self.dialect.clone()],
        )
    }

    fn body_layer(&self, request: &J::Value, layer: &Value) -> JsResult<J> {
        let js = self.js;
        match layer.as_str() {
            Some("route") => js.get(&self.options, "body"),
            Some("agent") => js.get(request, "providerOptionsBody"),
            _ => {
                let request = request.clone();
                let predicate = js.function(move |[candidate, _, _]| {
                    Ok(js.boolean(js.equal(&js.get(&candidate, "id")?, &js.get(&js.get(&request, "model")?, "id")?)))
                })?;
                let found = js.opt_call(&js.get(&self.options, "models")?, "find", &[predicate])?;
                js.opt_get(&found, "body")
            }
        }
    }

    fn transform(&self, request: &J::Value, body: J::Value) -> JsResult<J> {
        let js = self.js;
        let transform = js.get(&self.options, "transformRequest")?;
        if js.type_of(&transform) == Type::Undefined {
            return Ok(body);
        }
        let options = js.get(request, "options")?;
        let context = js.record(&[
            ("provider", js.get(&options, "provider")?),
            ("model", js.get(&js.get(request, "model")?, "id")?),
        ])?;
        for (source, field) in [(request, "agentId"), (&options, "signal")] {
            if !js.is_undefined(&js.get(source, field)?) {
                js.define(&context, field, &js.get(source, field)?)?;
            }
        }
        js.invoke(&transform, &self.options, &[body, context])
    }
}

fn pair(value: &Value) -> [&Value; 2] {
    [
        value.get(0).unwrap_or(&Value::Null),
        value.get(1).unwrap_or(&Value::Null),
    ]
}
