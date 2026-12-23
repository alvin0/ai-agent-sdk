mod admission;
use super::{Js, JsResult, Type, callback::bind_callback, iterable};
use crate::runtime::policy;

pub(super) fn invoke<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let [method, state, first] = js.read_slots(args, ["0", "1", "2"])?;
    let routes = Routes { js, state };
    let second = || js.get_static(args, "3");
    match js.text(&method).as_deref() {
        Some("create") => routes.create(first),
        Some("register") => routes.register(first, second()?),
        Some("install") => routes.install(first, second()?),
        Some("onAdaptersUpdated") => routes.subscribe(first),
        Some("listProviders") => routes.providers(),
        Some("registration") => routes.registration(first),
        Some("has") => routes.store("has", &[first]),
        Some("find") => routes.store("get", &[first]),
        _ => Err(js.error("TypeError", "Unknown registry routes operation")),
    }
}

struct Routes<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Routes<J> {
    fn get(&self, key: &'static str) -> JsResult<J> {
        self.js.get_static(&self.state, key)
    }

    fn store(&self, method: &'static str, args: &[J::Value]) -> JsResult<J> {
        self.js.call_static(&self.get("adapters")?, method, args)
    }

    fn hook(&self, method: &'static str, args: &[J::Value]) -> JsResult<J> {
        call(self.js, &self.get("hooks")?, method, args)
    }

    fn error(&self, message: J::Value, code: &str) -> JsResult<J, J::Error> {
        let js = self.js;
        let constructor = js.get_static(&self.get("hooks")?, "ModelError")?;
        Ok(js.throw(js.construct(&constructor, &[message, js.string(code)])?))
    }

    fn install(&self, plugin: J::Value, middleware: J::Value) -> JsResult<J> {
        let js = self.js;
        let prepare = super::callback::callback_with(js, &self.state, |js, state, args| {
            let arg = |index| args.get(index).cloned().unwrap_or_else(|| js.undefined());
            js.array(&Routes { js, state }.prepare(arg(0), arg(1), (arg(2), arg(3)))?)
        })?;
        let emit = bind_callback(js, &self.state, move |[state, _, _]| Routes { js, state }.emit())?;
        let host = js.record_static(&[
            ("adapters", self.get("adapters")?),
            ("middleware", middleware),
            ("plugins", self.get("plugins")?),
            ("prepareRoutes", prepare),
            ("emitAdaptersUpdated", emit),
        ])?;
        self.hook("installProviderPlugin", &[plugin, host])
    }

    fn prepare(
        &self,
        providers: J::Value,
        adapter: J::Value,
        (owned, owner): (J::Value, J::Value),
    ) -> JsResult<J, Vec<J::Value>> {
        let js = self.js;
        let unique = js.new_instance("Set", &[])?;
        let mut registrations = Vec::new();
        iterable::for_each(js, &providers, |provider| {
            self.admit(&provider, &unique, &owned)?;
            let method = js.get_static(&adapter, "providerInfo")?;
            let hooks = self.get("hooks")?;
            // Admission already proved the route is a non-empty string.
            // Only the exact SDK method guarantees id == name == route.
            let info = if js.equal(&method, &js.get_static(&hooks, "defaultProviderInfo")?) {
                None
            } else {
                let info = js.invoke(&method, &adapter, std::slice::from_ref(&provider))?;
                call(js, &hooks, "validateAdapterInfo", &[provider.clone(), info.clone()])?;
                Some(info)
            };
            js.call_static(&unique, "add", std::slice::from_ref(&provider))?;
            registrations.push(self.prepared_row(&adapter, provider, (info.as_ref(), &owner))?);
            Ok(())
        })?;
        Ok(registrations)
    }

    fn admit(&self, provider: &J::Value, unique: &J::Value, owned: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let args = std::slice::from_ref(provider);
        let code = policy::decide(0, |fact| -> JsResult<J, u32> {
            let yes = match fact {
                0 => js.type_of(provider) == Type::String && !js.equal(provider, &js.string("")),
                1 => js.truthy(&js.call_static(unique, "has", args)?),
                2 => js.truthy(&self.store("has", args)?),
                _ => js.truthy(&js.call_static(owned, "has", args)?),
            };
            Ok(u32::from(yes))
        })?;
        match code {
            0 => Ok(()),
            1 => Err(self.error(
                js.string("adapter provider route names must be non-empty strings"),
                "INVALID_ADAPTER",
            )?),
            _ => {
                let message = js.call_static(
                    &js.string("an adapter for provider route \""),
                    "concat",
                    &[provider.clone(), js.string("\" is already registered")],
                )?;
                Err(self.error(message, "DUPLICATE_ADAPTER")?)
            }
        }
    }

    fn prepared_row(
        &self,
        adapter: &J::Value,
        provider: J::Value,
        (info, owner): (Option<&J::Value>, &J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let (id, name) = if let Some(info) = info {
            (js.get_static(info, "id")?, js.get_static(info, "name")?)
        } else {
            (provider.clone(), provider.clone())
        };
        let metadata = js.record_static(&[("id", id), ("name", name)])?;
        let row = js.record_static(&[("adapter", adapter.clone()), ("provider", metadata)])?;
        if !js.is_undefined(owner) {
            js.spread(&row, owner.clone())?;
        }
        let policy = js.call_static(adapter, "providerRetryPolicy", std::slice::from_ref(&provider))?;
        let policy = if js.nullish(&policy) {
            let label = js.call_static(
                &js.string("provider \""),
                "concat",
                &[provider, js.string("\" retryPolicy")],
            )?;
            self.hook("resolveRetryPolicy", &[js.undefined(), label])?
        } else {
            policy
        };
        js.define(&row, "retryPolicy", &policy)?;
        Ok(row)
    }

    fn subscribe(&self, listener: J::Value) -> JsResult<J> {
        let js = self.js;
        let listeners = self.get("listeners")?;
        js.call_static(&listeners, "add", std::slice::from_ref(&listener))?;
        let captures = js.record_static(&[("listeners", listeners), ("listener", listener)])?;
        let released = std::cell::Cell::new(false);
        bind_callback(js, &captures, move |[state, _, _]| {
            if !released.replace(true) {
                js.call_static(
                    &js.get_static(&state, "listeners")?,
                    "delete",
                    &[js.get_static(&state, "listener")?],
                )?;
                js.set_static(&state, "listeners", &js.undefined())?;
                js.set_static(&state, "listener", &js.undefined())?;
            }
            Ok(js.undefined())
        })
    }

    fn emit(&self) -> JsResult<J> {
        let js = self.js;
        let listeners = self.get("listeners")?;
        if js.equal(&js.get_static(&listeners, "size")?, &js.number(0.0)) {
            return Ok(js.undefined());
        }
        let list = super::model_metadata::array_copy(js, listeners)?;
        for listener in js.elements(&list)? {
            if let Err(error) = js.invoke(&listener, &js.undefined(), &[]) {
                js.caught(error)?;
            }
        }
        Ok(js.undefined())
    }

    fn providers(&self) -> JsResult<J> {
        let js = self.js;
        let values = super::model_metadata::array_copy(js, self.store("values", &[])?)?;
        let copy = js.function(move |[row, _, _]| {
            let value = js.object()?;
            js.spread(&value, js.get_static(&row, "provider")?)?;
            Ok(value)
        })?;
        js.call_static(&values, "map", &[copy])
    }

    fn registration(&self, provider: J::Value) -> JsResult<J> {
        let js = self.js;
        let row = self.store("get", std::slice::from_ref(&provider))?;
        if js.is_undefined(&row) {
            let message = js.call_static(
                &js.string("no adapter registered for provider route \""),
                "concat",
                &[provider, js.string("\"")],
            )?;
            return Err(self.error(message, "NO_ADAPTER")?);
        }
        Ok(row)
    }
}

fn call<J: Js>(js: J, hooks: &J::Value, name: &'static str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get_static(hooks, name)?, &js.undefined(), args)
}
