//! Embedding plugin capture: definition facts read once through policy, and a setup that hands
//! the author a scoped registrar bounded to the plugin's claimed routes.

use super::super::{
    Js, JsResult, Type,
    callback::{bind_callback, callback_with},
};
use super::{freeze, hook, policy, type_fault};

/// Reads the plugin definition through `embeddingPluginDefinition` and wraps its setup.
pub(super) fn capture<J: Js>(js: J, hooks: &J::Value, value: J::Value) -> JsResult<J> {
    let source = hook(js, hooks, "objectValue", &[value])?;
    let state = js.record(&[("hooks", hooks.clone()), ("source", source)])?;
    let effect = bind_callback(js, &state, move |[state, kind, payload]| {
        definition_fact(js, &state, &js.text(&kind).unwrap_or_default(), payload)
    })?;
    let facts = policy(
        js,
        hooks,
        ("embeddingPluginDefinition", js.null()),
        (effect, Some(type_fault(js)?)),
    )?;
    let claims = freeze(js, js.get(&facts, "routes")?)?;
    if !js.is_undefined(&js.get(&facts, "defaultModel")?) {
        freeze(js, js.get(&facts, "defaultModel")?)?;
    }
    js.set(&state, "claims", &claims)?;
    let plugin = js.object()?;
    js.spread(&plugin, facts)?;
    let setup = bind_callback(js, &state, move |[state, registrar, _]| setup(js, &state, registrar))?;
    js.set(&plugin, "setup", &setup)?;
    freeze(js, plugin)
}

/// `arrayData(value, limit).map(scalar)`.
fn scalars<J: Js>(js: J, hooks: &J::Value, value: J::Value, limit: J::Value) -> JsResult<J> {
    let items = hook(js, hooks, "arrayData", &[value, limit])?;
    js.call(&items, "map", &[js.get(hooks, "scalar")?])
}

fn definition_fact<J: Js>(js: J, state: &J::Value, kind: &str, payload: J::Value) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let source = js.get(state, "source")?;
    let own = |key: &str, required: bool| {
        let mut args = vec![source.clone(), js.string(key)];
        if !required {
            args.push(js.boolean(false));
        }
        hook(js, &hooks, "ownData", &args)
    };
    match kind {
        "setup" => {
            js.set(
                state,
                "authorSetup",
                &hook(js, &hooks, "capturedMethod", &[source.clone(), js.string("setup")])?,
            )?;
            Ok(js.null())
        }
        "routes" => scalars(js, &hooks, own("routes", true)?, payload),
        "defaultModel" => {
            let target = own(kind, false)?;
            if js.is_undefined(&target) {
                return Ok(js.null());
            }
            hook(js, &hooks, "captureModelTarget", &[target, js.boolean(false)])
        }
        "family" => {
            let family = own(kind, false)?;
            if js.is_undefined(&family) {
                return Ok(js.null());
            }
            let value = hook(js, &hooks, "scalar", &[family])?;
            Ok(if js.nullish(&value) { js.boolean(false) } else { value })
        }
        _ => hook(js, &hooks, "scalar", &[own(kind, true)?]),
    }
}

/// Runs the author's setup with a frozen registrar; a returned cleanup is wrapped to return nothing.
fn setup<J: Js>(js: J, state: &J::Value, registrar: J::Value) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let logger = js.call(
        &js.global_value("Reflect")?,
        "get",
        &[registrar.clone(), js.string("logger")],
    )?;
    let check = bind_callback(js, &logger, move |[logger, key, _]| {
        if js.is_undefined(&logger) {
            return Ok(js.boolean(false));
        }
        let key = js.text(&key).unwrap_or_default();
        Ok(js.boolean(js.type_of(&js.get(&logger, &key)?) == Type::Function))
    })?;
    policy(
        js,
        &hooks,
        ("embeddingPluginSelection", js.string("logger")),
        (check, Some(type_fault(js)?)),
    )?;
    let context = js.record(&[
        ("hooks", hooks),
        ("registrar", registrar),
        ("claims", js.get(state, "claims")?),
    ])?;
    let register = callback_with(js, &context, move |js, context, args| {
        let at = |index: usize| args.get(index).cloned().unwrap_or_else(|| js.undefined());
        register(js, &context, at(0), at(1))
    })?;
    let scoped = freeze(
        js,
        js.record(&[("logger", logger), ("registerEmbeddingAdapter", register)])?,
    )?;
    let cleanup = js.invoke(&js.get(state, "authorSetup")?, &js.undefined(), &[scoped])?;
    if js.type_of(&cleanup) != Type::Function {
        return Ok(cleanup);
    }
    bind_callback(js, &cleanup, move |[cleanup, _, _]| {
        js.invoke(&cleanup, &js.undefined(), &[])?;
        Ok(js.undefined())
    })
}

/// Registers an adapter for its requested routes and models, defaulting to the claimed routes.
fn register<J: Js>(js: J, context: &J::Value, adapter: J::Value, options: J::Value) -> JsResult<J> {
    let hooks = js.get(context, "hooks")?;
    let claims = js.get(context, "claims")?;
    let state = js.record(&[("hooks", hooks.clone()), ("options", options)])?;
    let select = bind_callback(js, &state, move |[state, kind, limit]| {
        let field = js.text(&kind).unwrap_or_default();
        let options = js.get(&state, "options")?;
        if js.is_undefined(&js.opt_get(&options, &field)?) {
            return Ok(js.null());
        }
        scalars(js, &js.get(&state, "hooks")?, js.get(&options, &field)?, limit)
    })?;
    let selection = policy(
        js,
        &hooks,
        ("embeddingPluginSelection", claims.clone()),
        (select, Some(type_fault(js)?)),
    )?;
    let (routes, models) = (js.get(&selection, "0")?, js.get(&selection, "1")?);
    let routes = if js.type_of(&routes) == Type::Null {
        claims
    } else {
        freeze(js, routes)?
    };
    let models = if js.type_of(&models) == Type::Null {
        js.undefined()
    } else {
        freeze(js, models)?
    };
    js.call(
        &js.get(context, "registrar")?,
        "registerEmbeddingAdapter",
        &[routes, adapter, models],
    )
}
