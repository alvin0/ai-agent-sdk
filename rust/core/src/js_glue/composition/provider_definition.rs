use super::session_config::{hook, set_defined};
use crate::js_glue::{Js, JsResult, Type, callback::callback_with, session::freeze};

pub(super) fn capture<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let input = js.get(args, "0")?;
    let hooks = js.get(args, "1")?;
    let source = hook(js, &hooks, "objectValue", &[input])?;
    let read = |key, required| {
        hook(
            js,
            &hooks,
            "ownData",
            &[source.clone(), js.string(key), js.boolean(required)],
        )
    };
    let text = |value, limit| hook(js, &hooks, "boundedText", &[value, js.number(limit)]);
    let limits = js.get(&hooks, "COMPOSITION_LIMITS")?;
    let number = |key| -> JsResult<J, f64> { Ok(js.numeric(&js.get(&limits, key)?).unwrap_or_default()) };
    let id = text(read("id", true)?, number("identityBytes")?)?;
    let display_name = text(read("displayName", true)?, number("displayNameBytes")?)?;
    let family = read("family", false)?;
    let family = if js.is_undefined(&family) {
        family
    } else {
        text(family, number("identityBytes")?)?
    };
    let routes = hook(
        js,
        &hooks,
        "arrayData",
        &[read("routes", true)?, js.get(&limits, "routesPerProvider")?],
    )?;
    let limit = js.number(number("identityBytes")?);
    let text_hook = js.get(&hooks, "boundedText")?;
    let map = js.function(move |[route, _, _]| js.invoke(&text_hook, &js.undefined(), &[route, limit.clone()]))?;
    let routes = js.call(&routes, "map", &[map])?;
    let model = default_model(js, &hooks, &routes, || read("defaultModel", false))?;
    let method = hook(js, &hooks, "capturedMethod", &[source, js.string("setup")])?;
    let claims = freeze(js, routes)?;
    let data = js.record(&[("method", method), ("claims", claims.clone())])?;
    let setup = callback_with(js, &data, |js, data, args| {
        let registrar = args.first().cloned().unwrap_or_else(|| js.undefined());
        setup(js, &data, registrar)
    })?;
    let plugin = js.record(&[
        ("kind", js.string("model-provider-plugin")),
        ("apiVersion", js.get(&hooks, "PROVIDER_PLUGIN_API_VERSION")?),
        ("id", id),
        ("displayName", display_name),
        ("routes", claims),
    ])?;
    set_defined(js, &plugin, "family", family)?;
    set_defined(js, &plugin, "defaultModel", model)?;
    js.define(&plugin, "setup", &setup)?;
    freeze(js, plugin)
}

fn default_model<J: Js>(
    js: J,
    hooks: &J::Value,
    routes: &J::Value,
    read_default: impl FnOnce() -> JsResult<J>,
) -> JsResult<J> {
    let unique = js.new_instance("Set", std::slice::from_ref(routes))?;
    let length = js.get(routes, "length")?;
    if js.equal(&length, &js.number(0.0)) || !js.equal(&length, &js.get(&unique, "size")?) {
        return Err(js.error("TypeError", "Provider route claims must be non-empty and unique"));
    }
    let value = read_default()?;
    let model = if js.is_undefined(&value) {
        value
    } else {
        let model = hook(js, hooks, "captureModelTarget", &[value, js.boolean(false)])?;
        if !js.truthy(&js.call(routes, "includes", &[js.get(&model, "provider")?])?) {
            return Err(js.error("TypeError", "Provider default model route is not claimed"));
        }
        model
    };
    Ok(model)
}

fn setup<J: Js>(js: J, state: &J::Value, registrar: J::Value) -> JsResult<J> {
    let logger = js.call(
        &js.global_value("Reflect")?,
        "get",
        &[registrar.clone(), js.string("logger")],
    )?;
    if js.is_undefined(&logger)
        || js.type_of(&js.get(&logger, "child")?) != Type::Function
        || js.type_of(&js.get(&logger, "info")?) != Type::Function
        || js.type_of(&js.get(&logger, "error")?) != Type::Function
    {
        return Err(js.error("TypeError", "Composable provider setup requires a runtime-bound logger"));
    }
    let data = js.record(&[("registrar", registrar.clone()), ("claims", js.get(state, "claims")?)])?;
    let register = callback_with(js, &data, |js, data, args| {
        let adapter = args.first().cloned().unwrap_or_else(|| js.undefined());
        let selected = args.get(1).cloned().unwrap_or_else(|| js.undefined());
        let selected = if js.is_undefined(&selected) {
            js.get(&data, "claims")?
        } else {
            selected
        };
        js.call(&js.get(&data, "registrar")?, "registerAdapter", &[selected, adapter])
    })?;
    let use_middleware = callback_with(js, &registrar, |js, registrar, args| {
        js.call(
            &registrar,
            "use",
            &[args.first().cloned().unwrap_or_else(|| js.undefined())],
        )
    })?;
    let scoped = freeze(
        js,
        js.record(&[
            ("logger", logger),
            ("registerAdapter", register),
            ("use", use_middleware),
        ])?,
    )?;
    let cleanup = js.invoke(&js.get(state, "method")?, &js.undefined(), &[scoped])?;
    if js.type_of(&cleanup) != Type::Function {
        return Ok(cleanup);
    }
    callback_with(js, &cleanup, |js, cleanup, _| {
        js.invoke(&cleanup, &js.undefined(), &[])?;
        Ok(js.undefined())
    })
}
