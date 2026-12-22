use super::{embedding_input, from_host, policy, scalar, session_config::set_defined, to_host};
use crate::js_glue::{Js, JsResult, Type, callback::callback_with, session::freeze, sync_policy::overlay};
use serde_json::{Value, json};
use std::slice::from_ref;

pub(super) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let data = js.record(&[
        ("state", js.get(args, "0")?),
        ("hooks", js.get(args, "1")?),
        ("entries", js.new_instance("Map", &[])?),
        ("listeners", js.new_instance("Map", &[])?),
        ("listenerIds", js.new_instance("WeakMap", &[])?),
    ])?;
    let dispatch = callback_with(js, &data, |js, data, args| {
        let name = js.text(&arg(js, args, 0)).unwrap_or_default();
        Registry { js, data }.method(&name, args.get(1..).unwrap_or_default())
    })?;
    Ok(dispatch)
}

fn arg<J: Js>(js: J, args: &[J::Value], index: usize) -> J::Value {
    args.get(index).cloned().unwrap_or_else(|| js.undefined())
}

struct Registry<J: Js> {
    js: J,
    data: J::Value,
}

impl<J: Js> Registry<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.data, key)
    }

    fn state(&self, action: &str, value: J::Value) -> JsResult<J> {
        let js = self.js;
        js.invoke(&self.get("state")?, &js.undefined(), &[js.string(action), value])
    }

    fn method(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let first = arg(js, args, 0);
        match name {
            "register" => self.register(first, arg(js, args, 1), arg(js, args, 2)),
            "resolve" => self.resolve(first, arg(js, args, 1)),
            "hasRoute" => self.state("hasRoute", to_host(js, &scalar(js, first)?)?),
            "listRoutes" => freeze(js, self.state("routes", js.undefined())?),
            "onAdaptersUpdated" => self.subscribe(first),
            _ => Err(js.error("TypeError", "Unknown embedding registry operation")),
        }
    }

    fn fault_policy(
        &self,
        operation: &str,
        input: &Value,
        effect: impl FnMut(&str, Value) -> JsResult<J, Value>,
    ) -> JsResult<J, Value> {
        let js = self.js;
        let fault = js.get(&self.get("hooks")?, "registrationError")?;
        embedding_input::policy((js, &fault), operation, input, effect)
    }

    fn register(&self, routes: J::Value, adapter: J::Value, models: J::Value) -> JsResult<J> {
        let js = self.js;
        let mut cursor = js.undefined();
        let list = self.fault_policy("embeddingModels", &Value::Null, |kind, _| {
            if kind == "nextModel" {
                return next(js, &cursor);
            }
            if js.is_undefined(&models) {
                return Ok(Value::Null);
            }
            if !nonempty_array(js, &models)? {
                return Ok(Value::Bool(false));
            }
            cursor = iterator(js, &models)?;
            Ok(Value::Bool(true))
        })?;
        let id = self.state("allocate", js.undefined())?;
        let models = to_host(js, &list)?;
        self.install((id.clone(), models.clone()), (&routes, &adapter), false)?;
        let data = js.record(&[
            ("registry", self.data.clone()),
            ("id", id),
            ("models", models),
            ("adapter", adapter),
        ])?;
        let dispose = callback_with(js, &data, |js, data, _| {
            let registry = Registry {
                js,
                data: js.get(&data, "registry")?,
            };
            registry.dispose(js.get(&data, "id")?)
        })?;
        let replace = callback_with(js, &data, |js, data, args| {
            let registry = Registry {
                js,
                data: js.get(&data, "registry")?,
            };
            registry.install(
                (js.get(&data, "id")?, js.get(&data, "models")?),
                (&arg(js, args, 0), &js.get(&data, "adapter")?),
                true,
            )
        })?;
        js.set(&dispose, "replace", &replace)?;
        Ok(dispose)
    }

    fn install(
        &self,
        (id, models): (J::Value, J::Value),
        (routes, adapter): (&J::Value, &J::Value),
        replace: bool,
    ) -> JsResult<J> {
        let js = self.js;
        let facts =
            json!({"id":from_host(js, id.clone())?, "models":from_host(js, models.clone())?, "replace":replace});
        let mut registration = Installation {
            registry: self,
            routes,
            adapter,
            models,
            id,
            entries: js.new_instance("Map", &[])?,
            cursor: js.undefined(),
            provider: js.undefined(),
        };
        self.fault_policy("embeddingRegistration", &facts, |kind, payload| {
            registration.effect(kind, payload)
        })?;
        Ok(js.undefined())
    }

    fn dispose(&self, id: J::Value) -> JsResult<J> {
        let js = self.js;
        policy(js, "embeddingDispose", &from_host(js, id.clone())?, |kind, payload| {
            if kind == "topology" {
                return from_host(js, self.state("topology", js.undefined())?);
            }
            js.call(&self.get("entries")?, "delete", from_ref(&id))?;
            self.publish(&payload)
        })?;
        Ok(js.undefined())
    }

    fn resolve(&self, route: J::Value, model: J::Value) -> JsResult<J> {
        let js = self.js;
        let claim = js.record(&[
            ("route", to_host(js, &scalar(js, route.clone())?)?),
            ("model", to_host(js, &scalar(js, model.clone())?)?),
        ])?;
        let claim = self.state("resolve", claim)?;
        let entry = if js.nullish(&claim) {
            js.undefined()
        } else {
            let group = js.call(&self.get("entries")?, "get", &[js.get(&claim, "id")?])?;
            js.opt_call(&group, "get", from_ref(&route))?
        };
        if js.is_undefined(&entry) {
            let fault = js.get(&self.get("hooks")?, "embeddingFault")?;
            let result = embedding_input::policy((js, &fault), "embeddingMissing", &Value::Null, |kind, _| {
                let value = missing_field(kind, &route, &model);
                Ok(json!([
                    from_host(js, js.global_call("String", from_ref(value))?)?,
                    js.type_of(value) == Type::String
                ]))
            })?;
            return to_host(js, &result);
        }
        let view = overlay(js, entry.clone())?;
        js.set(&view, "provider", &overlay(js, js.get(&entry, "provider")?)?)?;
        if !js.is_undefined(&js.get(&entry, "models")?) {
            let models = super::super::iterable::collect(js, &js.get(&entry, "models")?)?;
            js.set(&view, "models", &freeze(js, models)?)?;
        }
        freeze(js, view)
    }

    fn subscribe(&self, listener: J::Value) -> JsResult<J> {
        let js = self.js;
        let ids = self.get("listenerIds")?;
        let id = js.call(&ids, "get", from_ref(&listener))?;
        let id = if js.nullish(&id) {
            self.state("allocate", js.undefined())?
        } else {
            id
        };
        js.call(&ids, "set", &[listener.clone(), id.clone()])?;
        js.call(&self.get("listeners")?, "set", &[id.clone(), listener])?;
        self.state("subscribe", id.clone())?;
        let data = js.record(&[("registry", self.data.clone()), ("id", id)])?;
        callback_with(js, &data, |js, data, _| {
            let registry = Registry {
                js,
                data: js.get(&data, "registry")?,
            };
            let id = js.get(&data, "id")?;
            registry.state("unsubscribe", id.clone())?;
            js.call(&registry.get("listeners")?, "delete", &[id])?;
            Ok(js.undefined())
        })
    }

    fn publish(&self, topology: &Value) -> JsResult<J, Value> {
        let js = self.js;
        let ids = self.state("publish", to_host(js, topology)?)?;
        let entries = self.get("listeners")?;
        let listeners = js
            .elements(&ids)?
            .into_iter()
            .map(|id| js.call(&entries, "get", &[id]))
            .collect::<JsResult<J, Vec<_>>>()?;
        for listener in listeners {
            if let Err(error) = js.invoke(&listener, &js.undefined(), &[]) {
                js.caught(error)?;
            }
        }
        Ok(Value::Null)
    }
}

struct Installation<'a, J: Js> {
    registry: &'a Registry<J>,
    routes: &'a J::Value,
    adapter: &'a J::Value,
    models: J::Value,
    id: J::Value,
    entries: J::Value,
    cursor: J::Value,
    provider: J::Value,
}

impl<J: Js> Installation<'_, J> {
    fn effect(&mut self, kind: &str, payload: Value) -> JsResult<J, Value> {
        let js = self.registry.js;
        match kind {
            "disposed" => Ok(json!(!js.truthy(&self.registry.state("registered", self.id.clone())?))),
            "routeList" => nonempty_array(js, self.routes).map(|value| json!(value)),
            "adapter" => self.capture_iterator(),
            "nextRoute" => next(js, &self.cursor),
            "topology" => from_host(js, self.registry.state("topology", js.undefined())?),
            "provider" => {
                self.provider = js.call(self.adapter, "providerInfo", &[to_host(js, &payload)?])?;
                Ok(json!(js.type_of(&self.provider) == Type::Object))
            }
            "providerId" => scalar(js, js.get(&self.provider, "id")?),
            "providerNameType" => Ok(json!(js.type_of(&js.get(&self.provider, "name")?) == Type::String)),
            "providerNameLength" => from_host(js, js.get(&js.get(&self.provider, "name")?, "length")?),
            "captureRoute" => self.capture_route(to_host(js, &payload)?),
            "commit" => {
                js.call(
                    &self.registry.get("entries")?,
                    "set",
                    &[self.id.clone(), self.entries.clone()],
                )?;
                self.registry.publish(&payload)
            }
            _ => Ok(Value::Null),
        }
    }

    fn capture_iterator(&mut self) -> JsResult<J, Value> {
        let js = self.registry.js;
        if js.type_of(self.adapter) != Type::Object
            || js.type_of(&js.get(self.adapter, "embedBatch")?) != Type::Function
        {
            return Ok(Value::Bool(false));
        }
        self.cursor = iterator(js, self.routes)?;
        Ok(Value::Bool(true))
    }

    fn capture_route(&self, route: J::Value) -> JsResult<J, Value> {
        let js = self.registry.js;
        let retry = js.call(self.adapter, "providerRetryPolicy", from_ref(&route))?;
        let provider = freeze(
            js,
            js.record(&[
                ("id", js.get(&self.provider, "id")?),
                ("name", js.get(&self.provider, "name")?),
            ])?,
        )?;
        let entry = js.record(&[
            ("route", route.clone()),
            ("provider", provider),
            ("adapter", self.adapter.clone()),
        ])?;
        set_defined(js, &entry, "retryPolicy", retry)?;
        if !js.nullish(&self.models) {
            js.define(&entry, "models", &freeze(js, self.models.clone())?)?;
        }
        js.call(&self.entries, "set", &[route, freeze(js, entry)?])?;
        Ok(Value::Null)
    }
}

fn nonempty_array<J: Js>(js: J, array: &J::Value) -> JsResult<J, bool> {
    Ok(js.is_array(array)? && js.numeric(&js.get(array, "length")?).is_some_and(|length| length > 0.0))
}

fn iterator<J: Js>(js: J, items: &J::Value) -> JsResult<J> {
    let key = js.iterator_key(false)?;
    let method = js.call(&js.global_value("Reflect")?, "get", &[items.clone(), key])?;
    js.invoke(&method, items, &[])
}

fn next<J: Js>(js: J, cursor: &J::Value) -> JsResult<J, Value> {
    let row = js.call(cursor, "next", &[])?;
    if js.truthy(&js.get(&row, "done")?) {
        return Ok(Value::Null);
    }
    Ok(json!({"value":scalar(js, js.get(&row, "value")?)?}))
}

fn missing_field<'a, T>(kind: &str, route: &'a T, model: &'a T) -> &'a T {
    if kind == "route" { route } else { model }
}
