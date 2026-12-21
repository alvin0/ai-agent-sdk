use super::{
    capture_effects_with, from_host, policy, scalar,
    session_config::{hook, set_defined},
    to_host,
};
use crate::js_glue::{Js, JsResult, Type, callback::bind_callback};
use serde_json::{Value, json};
use std::slice::from_ref;

pub(super) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let dependencies = js.get_static(args, "0")?;
    let hooks = js.get_static(args, "1")?;
    let capacity = js.opt_get(&js.get_static(&dependencies, "options")?, "maxCachedHandles")?;
    let capacity = if js.is_undefined(&capacity) {
        Value::Null
    } else {
        option_scalar(js, capacity)?
    };
    let capacity = capture_effects_with::<J>(
        |effect| crate::composition::dispatch("embeddingHandleCapacity", &capacity, effect),
        |_, _| Ok(Value::Null),
        |fault| {
            configuration(
                js,
                &hooks,
                fault.get("message").and_then(Value::as_str).unwrap_or_default(),
            )
        },
    )?;
    let capacity = capacity.as_f64().unwrap_or_default();
    let state = hook(
        js,
        &hooks,
        "embeddingState",
        &[js.number(capacity.min(f64::from(u32::MAX)))],
    )?;
    let data = js.record_static(&[
        ("dependencies", dependencies.clone()),
        ("hooks", hooks),
        ("state", state),
        ("capacity", js.number(capacity)),
        ("handles", js.new_instance("Map", &[])?),
        ("references", js.new_instance("WeakMap", &[])?),
    ])?;
    let clear = bind_callback(js, &data, move |[data, _, _]| Manager { js, data }.clear())?;
    let unsubscribe = js.call(
        &js.get_static(&dependencies, "registry")?,
        "onAdaptersUpdated",
        &[clear],
    )?;
    js.set_static(&data, "unsubscribe", &unsubscribe)?;
    bind_callback(js, &data, move |[data, name, input]| {
        let manager = Manager { js, data };
        let name = js.text(&name);
        match name.as_deref() {
            Some("model") => manager.model(input),
            Some("size") => manager.state("size", js.undefined()),
            Some("dispose") => manager.dispose(),
            _ => Err(js.error("TypeError", "Unknown embedding manager operation")),
        }
    })
}

fn configuration<J: Js>(js: J, hooks: &J::Value, message: &str) -> J::Error {
    match hook(js, hooks, "embeddingConfigurationError", &[js.string(message)]) {
        Ok(error) => js.throw(error),
        Err(error) => error,
    }
}

struct Manager<J: Js> {
    js: J,
    data: J::Value,
}

impl<J: Js> Manager<J> {
    fn get(&self, key: &'static str) -> JsResult<J> {
        self.js.get_object_static(&self.data, key)
    }

    fn state(&self, name: &str, input: J::Value) -> JsResult<J> {
        let js = self.js;
        js.invoke(&self.get("state")?, &js.undefined(), &[js.string(name), input])
    }

    fn clear(&self) -> JsResult<J> {
        self.state("clear", self.js.undefined())?;
        self.js.call(&self.get("handles")?, "clear", &[])
    }

    fn dispose(&self) -> JsResult<J> {
        let js = self.js;
        if js.truthy(&self.state("dispose", js.undefined())?) {
            js.invoke(&self.get("unsubscribe")?, &js.undefined(), &[])?;
            self.clear()?;
        }
        Ok(js.undefined())
    }

    fn model(&self, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let dependencies = self.get("dependencies")?;
        let operations = js.get_static(&dependencies, "operations")?;
        let registry = js.get_static(&dependencies, "registry")?;
        let context = js.get_static(&dependencies, "context")?;
        let observation = js.get_static(&dependencies, "observation")?;
        let resource = js.get_static(&dependencies, "resource")?;
        js.call_static(&operations, "assertActive", &[])?;
        let hooks = self.get("hooks")?;
        let options = hook(js, &hooks, "captureHandleOptions", &[input])?;
        let key = if js.equal(&self.get("capacity")?, &js.number(0.0)) {
            js.null()
        } else {
            self.key(&options)?
        };
        let cached = self.state("lookup", key.clone())?;
        let handles = self.get("handles")?;
        if !js.nullish(&cached) {
            return js.call_static(&handles, "get", &[cached]);
        }
        let resolved = js.call(
            &registry,
            "resolve",
            &[js.get_static(&options, "provider")?, js.get_static(&options, "model")?],
        )?;
        let input = js.record_static(&[
            ("operations", operations),
            ("adapter", js.get_static(&resolved, "adapter")?),
            ("options", options),
        ])?;
        for (key, value) in [
            ("retryPolicy", js.get_static(&resolved, "retryPolicy")?),
            ("context", context),
            ("observation", observation),
            ("resource", resource),
        ] {
            set_defined(js, &input, key, value)?;
        }
        let handle = hook(js, &hooks, "createEmbeddingModelHandle", &[input])?;
        if !js.nullish(&key) {
            let remembered = self.state("remember", key)?;
            js.call_static(&handles, "delete", &[js.get_static(&remembered, "1")?])?;
            js.call_static(&handles, "set", &[js.get_static(&remembered, "0")?, handle.clone()])?;
        }
        Ok(handle)
    }

    fn key(&self, options: &J::Value) -> JsResult<J> {
        let js = self.js;
        let input = json!([
            from_host(js, js.get_static(options, "provider")?)?,
            from_host(js, js.get_static(options, "model")?)?
        ]);
        let value = policy(js, "embeddingManagerKey", &input, |kind, value| {
            let field = value.as_str().unwrap_or_default();
            let limit = js.get_static(options, "batchLimits")?;
            let cache = js.get_static(options, "cache")?;
            match kind {
                "limit" if field == "estimateTokens" => self.reference(js.opt_get(&limit, field)?, true),
                "limit" => option_scalar(js, js.get(&limit, field)?),
                "cache" => Ok(json!([
                    option_scalar(js, js.get_static(&cache, "scope")?)?,
                    self.reference(js.get_static(&cache, "store")?, false)?
                ])),
                "fallback" => fallback_key(js, &js.get_static(options, "fallback")?),
                "present" => Ok(json!(!js.is_undefined(&js.get(options, field)?))),
                _ => option_scalar(js, js.get(options, field)?),
            }
        })?;
        to_host(js, &value)
    }

    fn reference(&self, value: J::Value, estimator: bool) -> JsResult<J, Value> {
        let js = self.js;
        if estimator && js.is_undefined(&value) {
            return Ok(Value::Null);
        }
        let kind = js.type_of(&value);
        if kind != Type::Function && (estimator || kind != Type::Object) {
            return Ok(Value::Bool(false));
        }
        let references = self.get("references")?;
        let existing = js.call_static(&references, "get", from_ref(&value))?;
        if !js.is_undefined(&existing) {
            return from_host(js, existing);
        }
        let id = self.state("allocate", js.undefined())?;
        let id = js.call(&js.string("ref-"), "concat", &[id])?;
        js.call_static(&references, "set", &[value, id.clone()])?;
        from_host(js, id)
    }
}

fn option_scalar<J: Js>(js: J, value: J::Value) -> JsResult<J, Value> {
    if js.type_of(&value) == Type::Number || js.is_undefined(&value) {
        return from_host(js, value);
    }
    let value = scalar(js, value)?;
    Ok(if value.is_null() { Value::Bool(false) } else { value })
}

fn fallback_key<J: Js>(js: J, values: &J::Value) -> JsResult<J, Value> {
    let mut rows = Vec::new();
    super::super::iterable::for_each(js, values, |value| {
        let row = if js.is_undefined(&value) {
            Value::Bool(false)
        } else {
            json!([
                option_scalar(js, js.get_static(&value, "model")?)?,
                option_scalar(js, js.get_static(&value, "compatibilityIdentity")?)?
            ])
        };
        rows.push(row);
        Ok(())
    })?;
    Ok(Value::Array(rows))
}
