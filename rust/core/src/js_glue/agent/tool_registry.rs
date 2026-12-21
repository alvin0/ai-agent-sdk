use super::{Js, JsResult, close_iterator, sync_iterator, tool_definition::execution_mode};
use crate::{js_glue::Type, tool::registry};
use serde_json::json;

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let method = js.text(&js.get(args, "0")?).unwrap_or_default();
    let instance = js.get(args, "1")?;
    let value = js.get(args, "2")?;
    let host = Registry { js, hooks };
    match method.as_str() {
        "filter" => host.initialize(
            &instance,
            js.record(&[
                ("source", value),
                ("allow", js.get(args, "3")?),
                ("deny", js.get(args, "4")?),
            ])?,
        ),
        _ => host.call(&method, &instance, (value, args)),
    }
}

struct Registry<J: Js> {
    js: J,
    hooks: J::Value,
}

impl<J: Js> Registry<J> {
    fn state_map(&self) -> JsResult<J> {
        self.js.get(&self.hooks, "state")
    }

    fn initialize(&self, instance: &J::Value, state: J::Value) -> JsResult<J> {
        self.js
            .call(&self.state_map()?, "set", &[instance.clone(), state.clone()])?;
        Ok(state)
    }

    fn call(&self, method: &str, instance: &J::Value, (value, args): (J::Value, &J::Value)) -> JsResult<J> {
        let js = self.js;
        let state = js.call(&self.state_map()?, "get", std::slice::from_ref(instance))?;
        match method {
            "register" => self.register(&state, value),
            "registerAll" => self.register_all(instance, &value),
            "mode" => execution_mode(js, &js.call(&state, "get", &[value])?, js.get(args, "3")?),
            "view" => self.view(instance, &state, &value),
            "filterGet" => filtered_value(js, &state, value, "get"),
            "filterHas" => filtered_value(js, &state, value, "has"),
            "filterNames" => filtered_list(js, &state, "names"),
            "filterSchemas" => filtered_list(js, &state, "schemas"),
            "filterMode" => execution_mode(js, &js.call(instance, "get", &[value])?, js.get(args, "3")?),
            _ => Err(js.error("TypeError", "Unknown tool registry operation")),
        }
    }

    fn register(&self, tools: &J::Value, entry: J::Value) -> JsResult<J> {
        let js = self.js;
        let validated = js.call(&self.hooks, "isValidatedControl", std::slice::from_ref(&entry))?;
        if !js.truthy(&validated) {
            self.validate(&entry)?;
        }
        if js.truthy(&js.call(tools, "has", &[js.get(&entry, "name")?])?) {
            let name = js.get(&entry, "name")?;
            return Err(self.named_error(registry::RegistryError::Duplicate, name));
        }
        js.call(tools, "set", &[js.get(&entry, "name")?, entry.clone()])?;
        let dispose = js.function(move |[tools, entry, _]| {
            if js.equal(&js.call(&tools, "get", &[js.get(&entry, "name")?])?, &entry) {
                js.call(&tools, "delete", &[js.get(&entry, "name")?])?;
            }
            Ok(js.undefined())
        })?;
        js.call(&dispose, "bind", &[js.undefined(), tools.clone(), entry])
    }

    fn validate(&self, definition: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        for field in ["name", "description", "parameters", "execute", "timeoutMs"] {
            let value = js.get(definition, field)?;
            let valid = match field {
                "name" | "description" => js.type_of(&value) == Type::String && js.truthy(&js.get(definition, field)?),
                "parameters" => {
                    matches!(js.type_of(&value), Type::Object | Type::Null)
                        && js.type_of(&js.get(definition, field)?) != Type::Null
                }
                "execute" => js.type_of(&value) == Type::Function,
                _ => {
                    js.is_undefined(&value)
                        || (js.numeric(&js.get(definition, field)?).is_some_and(f64::is_finite)
                            && js.numeric(&js.get(definition, field)?).is_some_and(|value| value > 0.0))
                }
            };
            if !valid {
                return self.invalid_field(definition, field);
            }
        }
        Ok(())
    }

    fn invalid_field(&self, definition: &J::Value, field: &str) -> JsResult<J, ()> {
        let js = self.js;
        let name = if field == "name" {
            None
        } else {
            js.text(&js.get(definition, "name")?)
        };
        let message = crate::tool::result::registry_field(&json!({"field": field, "name": name}));
        Err(self.error(js.string(message.as_str().unwrap_or("invalid tool")), "INVALID_TOOL"))
    }

    fn register_all(&self, instance: &J::Value, entries: &J::Value) -> JsResult<J> {
        let js = self.js;
        let disposers = js.array(&[])?;
        if let Err(error) = install_all(js, instance, entries, &disposers) {
            dispose_all(js, &disposers)?;
            return Err(error);
        }
        let dispose = js.function(move |[disposers, _, _]| {
            dispose_all(js, &disposers)?;
            Ok(js.undefined())
        })?;
        js.call(&dispose, "bind", &[js.undefined(), disposers])
    }

    fn view(&self, instance: &J::Value, state: &J::Value, filter: &J::Value) -> JsResult<J> {
        let js = self.js;
        let allow = spread_entries(js, js.get(filter, "allow")?)?;
        let deny = spread_entries(js, js.get(filter, "deny")?)?;
        for name in allow.into_iter().chain(deny) {
            if !js.truthy(&js.call(state, "has", std::slice::from_ref(&name))?) {
                return Err(self.named_error(registry::RegistryError::UnknownFilter, name));
            }
        }
        let allow = if js.is_undefined(&js.get(filter, "allow")?) {
            js.undefined()
        } else {
            js.new_instance("Set", &[js.get(filter, "allow")?])?
        };
        let deny = js.get(filter, "deny")?;
        let deny = if js.nullish(&deny) { js.array(&[])? } else { deny };
        js.construct(
            &js.get(&self.hooks, "FilteredCatalog")?,
            &[instance.clone(), allow, js.new_instance("Set", &[deny])?],
        )
    }

    fn named_error(&self, error: registry::RegistryError, name: J::Value) -> J::Error {
        let js = self.js;
        let (prefix, suffix) = error.message_parts();
        let message = js.call(&js.string(prefix), "concat", &[name, js.string(suffix)]);
        match message {
            Ok(message) => self.error(message, error.code()),
            Err(error) => error,
        }
    }

    fn error(&self, message: J::Value, code: &str) -> J::Error {
        let js = self.js;
        match js
            .get(&self.hooks, "AgentSdkError")
            .and_then(|class| js.construct(&class, &[message, js.string(code)]))
        {
            Ok(value) => js.throw(value),
            Err(error) => error,
        }
    }
}

fn spread_entries<J: Js>(js: J, items: J::Value) -> JsResult<J, Vec<J::Value>> {
    if js.nullish(&items) {
        return Ok(Vec::new());
    }
    let iterator = sync_iterator(js, &items)?;
    let next = js.get(&iterator, "next")?;
    let mut values = Vec::new();
    loop {
        let step = js.invoke(&next, &iterator, &[])?;
        if js.truthy(&js.get(&step, "done")?) {
            return Ok(values);
        }
        values.push(js.get(&step, "value")?);
    }
}

fn install_all<J: Js>(js: J, registry: &J::Value, entries: &J::Value, disposers: &J::Value) -> JsResult<J, ()> {
    let iterator = sync_iterator(js, entries)?;
    let next = js.get(&iterator, "next")?;
    loop {
        let item = js.invoke(&next, &iterator, &[])?;
        if js.truthy(&js.get(&item, "done")?) {
            return Ok(());
        }
        let entry = js.get(&item, "value")?;
        let result = js
            .call(registry, "register", &[entry])
            .and_then(|dispose| js.call(disposers, "push", &[dispose]));
        if let Err(error) = result {
            close_iterator(js, &iterator);
            return Err(error);
        }
    }
}

fn dispose_all<J: Js>(js: J, disposers: &J::Value) -> JsResult<J, ()> {
    for dispose in js.elements(&js.call(disposers, "reverse", &[])?)? {
        js.invoke(&dispose, &js.undefined(), &[])?;
    }
    Ok(())
}

fn exposed<J: Js>(js: J, state: &J::Value, name: &J::Value) -> JsResult<J, bool> {
    let denied = js.call(&js.get(state, "deny")?, "has", std::slice::from_ref(name))?;
    let allowed = if js.truthy(&denied) {
        None
    } else {
        let allow = js.get(state, "allow")?;
        let result = js.opt_call(&allow, "has", std::slice::from_ref(name))?;
        (js.type_of(&result) == Type::Boolean).then(|| js.truthy(&result))
    };
    Ok(registry::exposed(js.equal(&denied, &js.boolean(true)), allowed))
}

fn filtered_value<J: Js>(js: J, state: &J::Value, name: J::Value, method: &str) -> JsResult<J> {
    if exposed(js, state, &name)? {
        return js.call(&js.get(state, "source")?, method, &[name]);
    }
    Ok(if method == "has" {
        js.boolean(false)
    } else {
        js.undefined()
    })
}

fn filtered_list<J: Js>(js: J, state: &J::Value, method: &'static str) -> JsResult<J> {
    let list = js.call(&js.get(state, "source")?, method, &[])?;
    let callback = js.function(move |[state, value, _]| {
        let name = if method == "schemas" {
            js.get(&value, "name")?
        } else {
            value
        };
        Ok(js.boolean(exposed(js, &state, &name)?))
    })?;
    js.call(
        &list,
        "filter",
        &[js.call(&callback, "bind", &[js.undefined(), state.clone()])?],
    )
}
