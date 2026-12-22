use super::{Js, JsResult, freeze};
use crate::js_glue::{Type, callback::callback_with};
use std::slice::from_ref;

pub(super) fn definition<J: Js>(js: J, source: &J::Value, hooks: J::Value) -> JsResult<J> {
    object(js, source)?;
    let id = own(js, source, "id", true)?;
    identity(js, &id, "MCP server id")?;
    let logger = own(js, source, "logger", false)?;
    if !js.is_undefined(&logger)
        && (js.nullish(&logger) || !matches!(js.type_of(&logger), Type::Object | Type::Function))
    {
        return Err(js.error("TypeError", "MCP server logger is invalid"));
    }
    let tools = catalog(js, own(js, source, "tools", false)?)?;
    let agents = agents(js, own(js, source, "agents", false)?)?;
    let defaults = js.get(&hooks, "MCP_SERVER_DEFAULTS")?;
    let max_input = limit(js, source, &defaults, ("maxRequestBytes", "maxInputBytes"))?;
    let max_output = limit(js, source, &defaults, ("maxResponseBytes", "maxOutputBytes"))?;
    let options = js.record(&[("name", id), ("version", js.string("1.0.0"))])?;
    if !js.is_undefined(&logger) {
        js.define(&options, "logger", &logger)?;
    }
    if !js.is_undefined(&tools) {
        js.define(&options, "tools", &tools)?;
    }
    js.define(&options, "maxInputBytes", &max_input)?;
    js.define(&options, "maxOutputBytes", &max_output)?;
    let options = freeze(js, options)?;
    let preferred = freeze(js, js.record(&[("agents", agents)])?)?;
    js.call(&hooks, "attachPreferredState", &[options.clone(), preferred])?;
    js.record(&[
        ("hooks", hooks),
        ("options", options),
        ("maxInputBytes", max_input),
        ("maxOutputBytes", max_output),
    ])
}

fn agents<J: Js>(js: J, source: J::Value) -> JsResult<J> {
    if js.is_undefined(&source) {
        return freeze(js, js.object()?);
    }
    object(js, &source)?;
    let reflect = js.global_value("Reflect")?;
    let keys = js.call(&reflect, "ownKeys", from_ref(&source))?;
    let mut entries = Vec::new();
    for key in js.elements(&keys)? {
        if js.type_of(&key) != Type::String {
            return Err(js.error("TypeError", "MCP agent names must be strings"));
        }
        identity(js, &key, "MCP agent name")?;
        let agent = own_key(js, &source, &key, true)?;
        object(js, &agent)?;
        let generate = bind(js, &agent, method(js, &agent, "generate")?)?;
        let captured = freeze(js, js.record(&[("generate", generate)])?)?;
        entries.push(js.array(&[key, captured])?);
    }
    let agents = js.call(&js.global_value("Object")?, "fromEntries", &[js.array(&entries)?])?;
    freeze(js, agents)
}

fn catalog<J: Js>(js: J, source: J::Value) -> JsResult<J> {
    if js.is_undefined(&source) {
        return Ok(source);
    }
    object(js, &source)?;
    let mut methods = Vec::new();
    for key in ["get", "has", "names", "schemas", "executionMode"] {
        methods.push((key, method(js, &source, key)?));
    }
    let snapshot = js.get(&source, "experimentalForRequest")?;
    let bound = js.object()?;
    if js.truthy(&snapshot) {
        let state = js.record(&[("method", snapshot), ("receiver", source.clone())])?;
        let callback = callback_with(js, &state, |js, state, args| {
            let method = js.get(&state, "method")?;
            let receiver = js.get(&state, "receiver")?;
            js.call(&method, "call", &[receiver, super::arg(js, args, 0)])
        })?;
        js.set(&bound, "experimentalForRequest", &callback)?;
    }
    for (key, function) in methods {
        js.set(&bound, key, &bind(js, &source, function)?)?;
    }
    freeze(js, bound)
}

fn bind<J: Js>(js: J, receiver: &J::Value, function: J::Value) -> JsResult<J> {
    let state = js.record(&[("function", function), ("receiver", receiver.clone())])?;
    callback_with(js, &state, |js, state, args| {
        js.invoke(&js.get(&state, "function")?, &js.get(&state, "receiver")?, args)
    })
}

fn object<J: Js>(js: J, value: &J::Value) -> JsResult<J, ()> {
    if js.type_of(value) != Type::Object || js.is_array(value)? {
        return Err(js.error("TypeError", "Invalid MCP server definition"));
    }
    Ok(())
}

fn own<J: Js>(js: J, source: &J::Value, key: &str, required: bool) -> JsResult<J> {
    own_key(js, source, &js.string(key), required)
}

fn own_key<J: Js>(js: J, source: &J::Value, key: &J::Value, required: bool) -> JsResult<J> {
    let descriptor = js.call(
        &js.global_value("Object")?,
        "getOwnPropertyDescriptor",
        &[source.clone(), key.clone()],
    )?;
    if js.is_undefined(&descriptor) {
        if required {
            return Err(field_error(js, &["Missing MCP server field ", ""], key));
        }
        return Ok(js.undefined());
    }
    if !js.has(&descriptor, "value")? {
        return Err(field_error(js, &["MCP server field ", " must be data"], key));
    }
    js.get(&descriptor, "value")
}

fn field_error<J: Js>(js: J, [prefix, suffix]: &[&str; 2], key: &J::Value) -> J::Error {
    let error = js
        .call(&js.string(prefix), "concat", &[key.clone(), js.string(suffix)])
        .and_then(|message| js.new_instance("TypeError", &[message]));
    match error {
        Ok(error) => js.throw(error),
        Err(error) => error,
    }
}

fn method<J: Js>(js: J, owner: &J::Value, key: &str) -> JsResult<J> {
    let method = js.get(owner, key)?;
    if js.type_of(&method) != Type::Function {
        return Err(js.error("TypeError", &format!("MCP server method {key} is invalid")));
    }
    Ok(method)
}

fn identity<J: Js>(js: J, value: &J::Value, label: &str) -> JsResult<J, ()> {
    if js.type_of(value) == Type::String {
        let boxed = js.global_call("Object", from_ref(value))?;
        let length = js.numeric(&js.get(&boxed, "length")?).unwrap_or_default();
        if (1.0..=128.0).contains(&length) {
            return Ok(());
        }
    }
    Err(js.error("TypeError", &format!("{label} is invalid")))
}

fn limit<J: Js>(js: J, source: &J::Value, defaults: &J::Value, keys: (&str, &str)) -> JsResult<J> {
    let (public, internal) = keys;
    let value = own(js, source, public, false)?;
    let value = if js.nullish(&value) {
        js.get(defaults, internal)?
    } else {
        value
    };
    if !js
        .numeric(&value)
        .is_some_and(|value| (1.0..=9_007_199_254_740_991.0).contains(&value) && value.fract() == 0.0)
    {
        return Err(js.error("TypeError", &format!("MCP server {public} is invalid")));
    }
    Ok(value)
}
