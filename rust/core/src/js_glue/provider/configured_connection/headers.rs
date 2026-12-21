use super::super::values::{descriptor, freeze, is_array, plain_prototype, rehydrate};
use super::cache;
use crate::js_glue::{Js, JsResult, Type, callback::bind_shared};
use crate::provider_http::policy::{
    Fault,
    headers::{SOURCES, insert, ownership},
};
use serde_json::{Map, Value};

pub(super) struct Sources<'a, V> {
    pub hooks: &'a V,
    pub options: &'a V,
    pub config: &'a V,
    pub host: &'a V,
    pub provider: &'a V,
    pub signal: &'a V,
    pub context: &'a V,
    pub model: &'a V,
}
// Cache only provider-lifetime dictionaries. Per-operation layers are
// Rust rows, including the deferred ownership error. The single target
// dictionary is handed to discovery and fetch after auth succeeds.
pub(super) type Layer<V> = Vec<(String, V)>;

pub(super) fn resolve<J: Js>(js: J, state: Sources<'_, J::Value>) -> JsResult<J> {
    let hooks = state.hooks;
    let (route, entry) = prepare(js, &state)?;
    let mut cached = Vec::new();
    let mut rows = Vec::new();
    for (key, name) in SOURCES {
        let layer = select(js, &state, (&route, &entry), key)?;
        if js.nullish(&layer) {
            continue;
        }
        if matches!(key, "transport" | "attribution") {
            cached.push((name, layer));
        } else {
            rows.push((name, capture(js, hooks, &layer)?));
        }
    }
    let object = js.global_value("Object")?;
    let mut parts = vec![js.call_static(&object, "create", &[js.null()])?];
    for (name, layer) in cached {
        validate_owner(js, hooks, &layer, name)?;
        parts.push(layer);
    }
    let target = js.call_static(&object, "assign", &parts)?;
    for (name, headers) in rows {
        merge(js, hooks, &target, (name, headers))?;
    }
    Ok(target)
}

fn merge<J: Js>(js: J, hooks: &J::Value, target: &J::Value, (layer, rows): (&str, Layer<J::Value>)) -> JsResult<J, ()> {
    for (name, value) in rows {
        if let Err(fault) = ownership(&name, layer) {
            return Err(js.throw(rehydrate(js, hooks, fault)?));
        }
        js.set(target, &name, &value)?;
    }
    Ok(())
}

fn dictionary<J: Js>(js: J, hooks: &J::Value, input: &J::Value) -> JsResult<J> {
    let entries = capture(js, hooks, input)?;
    let target = js.call_static(&js.global_value("Object")?, "create", &[js.null()])?;
    for (name, value) in entries {
        js.set(&target, &name, &value)?;
    }
    freeze(js, target)
}

fn prepare<J: Js>(js: J, state: &Sources<'_, J::Value>) -> JsResult<J, (J::Value, J::Value)> {
    let options = state.options.clone();
    let headers = js.get_static(&options, "headers")?;
    let extra = if js.type_of(&headers) == Type::Function {
        let input = js.record_static(&[("provider", state.provider.clone())])?;
        let context = state.context.clone();
        if !js.is_undefined(&js.opt_get_static(&context, "agentId")?) {
            js.set_static(&input, "agentId", &js.get_static(&context, "agentId")?)?;
        }
        js.set_static(&input, "signal", &state.signal.clone())?;
        js.call_static(&options, "headers", &[input])?
    } else {
        js.get_static(&options, "headers")?
    };
    let model = state.model.clone();
    if !js.is_undefined(&model) {
        let models = js.get_static(&options, "models")?;
        if js.nullish(&models) {
            return Ok((extra, js.undefined()));
        }
        let matches = bind_shared(js, "matchModel", &model, |js, [model, entry, _]| {
            Ok(js.boolean(js.equal(&js.get_static(&entry, "id")?, &model)))
        })?;
        let entry = js.opt_call(&models, "find", &[matches])?;
        return Ok((extra, entry));
    }
    Ok((extra, js.undefined()))
}

fn select<J: Js>(
    js: J,
    state: &Sources<'_, J::Value>,
    (route, entry): (&J::Value, &J::Value),
    source: &str,
) -> JsResult<J> {
    let config = state.config.clone();
    let hooks = state.hooks.clone();
    let options = state.options.clone();
    let headers = match source {
        "transport" => {
            return cache(js, &config, "transport", || {
                let mut headers = js.get_static(&options, "baseHeaders")?;
                if js.nullish(&headers) {
                    headers = js.get_static(&hooks, "DEFAULT_TRANSPORT_HEADERS")?;
                }
                dictionary(js, &hooks, &headers)
            });
        }
        "attribution" => return attribution(js, &hooks, &config),
        "protocol" => {
            let protocol = js.get_static(&options, "protocol")?;
            let method = js.get_static(&protocol, "protocolHeaders")?;
            if js.nullish(&method) {
                js.undefined()
            } else {
                js.invoke(&method, &protocol, &[js.get(state.host, "dialect")?])?
            }
        }
        "route" => route.clone(),
        "model" => js.opt_get(entry, "headers")?,
        "agent" => js.opt_get(&js.opt_get(state.context, "providerOptions")?, "headers")?,
        _ => return Err(js.error("TypeError", "Unknown configured header source")),
    };
    Ok(headers)
}

fn attribution<J: Js>(js: J, hooks: &J::Value, config: &J::Value) -> JsResult<J> {
    let headers = crate::js_glue::attribution::render(js, "attributionHeaders", js.get_static(hooks, "APP_IDENTITY")?)?;
    let user_agent = js.get_static(&headers, "user-agent")?;
    let prior = js.get_static(config, "attribution")?;
    if js.equal(&js.opt_get_static(&prior, "userAgent")?, &user_agent) {
        return js.get_static(&prior, "layer");
    }
    let layer = dictionary(js, hooks, &headers)?;
    let record = js.record_static(&[("userAgent", user_agent), ("layer", layer)])?;
    js.set_static(config, "attribution", &record)?;
    js.get_static(&record, "layer")
}

fn validate_owner<J: Js>(js: J, hooks: &J::Value, headers: &J::Value, name: &str) -> JsResult<J> {
    let keys = js.call_static(&js.global_value("Object")?, "keys", std::slice::from_ref(headers))?;
    for key in js.elements(&keys)? {
        if let Err(fault) = ownership(&js.text(&key).unwrap_or_default(), name) {
            return Err(js.throw(rehydrate(js, hooks, fault)?));
        }
    }
    Ok(keys)
}

pub(super) fn authorized<J: Js>(
    js: J,
    hooks: &J::Value,
    rows: Layer<J::Value>,
    public: &J::Value,
) -> JsResult<J, (J::Value, J::Value)> {
    // Object.keys on the old detached dictionary visited array indexes
    // first, even when the source was a Proxy with custom ownKeys order.
    let mut keys = rows.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>();
    keys.sort_by_key(|key| {
        key.parse::<u32>()
            .ok()
            .filter(|n| n.to_string() == *key)
            .unwrap_or(u32::MAX)
    });
    let names = keys.into_iter().map(|key| js.string(key)).collect::<Vec<_>>();
    let names = freeze(js, js.array(&names)?)?;
    // The public dictionary belongs to this operation alone. It has never
    // been exposed to the auth callback or to a caller.
    merge(js, hooks, public, ("auth", rows))?;
    Ok((freeze(js, public.clone())?, names))
}

// Keep host strings opaque, including unpaired UTF-16 code units.
pub(super) fn capture<J: Js>(js: J, hooks: &J::Value, input: &J::Value) -> JsResult<J, Layer<J::Value>> {
    let invalid =
        |message| rehydrate(js, hooks, Fault::sdk("HTTP_HEADER_INVALID", message)).map(|value| js.throw(value));
    if js.type_of(input) != Type::Object || is_array(js, input)? {
        return Err(invalid("Headers must be a record")?);
    }
    if !plain_prototype(js, input)? {
        return Err(invalid("Headers must be a plain record")?);
    }
    let keys = js.call_static(&js.global_value("Reflect")?, "ownKeys", std::slice::from_ref(input))?;
    let mut rows = Vec::new();
    let mut names = Map::new();
    for key in js.elements(&keys)? {
        if js.type_of(&key) != Type::String {
            return Err(invalid("Header names must be strings")?);
        }
        let desc = descriptor(js, input, key.clone())?;
        if js.is_undefined(&desc) || !js.has(&desc, "value")? {
            return Err(invalid("Header values must not use accessors")?);
        }
        let value = js.get_static(&desc, "value")?;
        admit(js, hooks, (&mut rows, &mut names), (key, value))?;
    }
    Ok(rows)
}

// The result of one credential callback used to go through entries,
// fromEntries, ownKeys and a descriptor walk. Object.entries has already
// captured every enumerable own string and its value, including getters.
pub(super) fn single<J: Js>(js: J, hooks: &J::Value, resolved: &J::Value) -> JsResult<J, (Layer<J::Value>, J::Value)> {
    use super::super::values::{entries, from_entries};
    let headers = entries(js, js.get_static(resolved, "headers")?)?;
    let mut query = Vec::new();
    for pair in entries(js, js.get_static(resolved, "query")?)? {
        if !js.equal(&js.get_static(&pair, "0")?, &js.string("__proto__")) {
            query.push(pair);
        }
    }
    let mut rows = Vec::with_capacity(headers.len());
    let mut names = Map::new();
    for pair in headers {
        let key = js.get_static(&pair, "0")?;
        if !js.equal(&key, &js.string("__proto__")) {
            let value = js.get_static(&pair, "1")?;
            admit(js, hooks, (&mut rows, &mut names), (key, value))?;
        }
    }
    let query = if query.is_empty() {
        js.undefined()
    } else {
        from_entries(js, &query)?
    };
    Ok((rows, query))
}

fn admit<J: Js>(
    js: J,
    hooks: &J::Value,
    (rows, names): (&mut Layer<J::Value>, &mut Map<String, Value>),
    (key, value): (J::Value, J::Value),
) -> JsResult<J, ()> {
    let name = js.text(&js.call_static(&key, "toLowerCase", &[])?).unwrap_or_default();
    let length = js
        .text(&value)
        .filter(|text| !text.contains(['\r', '\n', '\0']))
        .map(|text| text.encode_utf16().count() as u64);
    if let Err(fault) = insert(names, name.clone(), Value::Null, length) {
        return Err(js.throw(rehydrate(js, hooks, fault)?));
    }
    rows.push((name, value));
    Ok(())
}
