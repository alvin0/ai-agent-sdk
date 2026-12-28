use super::{default, freeze, legacy, provider, routes, setup};
use crate::js_glue::{Js, JsResult, Type};

pub(super) fn adapter<J: Js>(js: J, hooks: &J::Value, options: &J::Value, composed: bool) -> JsResult<J> {
    if js.is_undefined(options) {
        return Err(js.error(
            "TypeError",
            "Cannot read properties of undefined (reading 'displayName')",
        ));
    }
    let runtime = js.call(hooks, "rust", &[])?;
    let source = js.call(
        &runtime,
        "configuration",
        &[js.string("gemini.generation"), options.clone()],
    )?;
    let config = js.object()?;
    js.spread(&config, source.clone())?;
    js.set(&config, "protocol", &js.get(hooks, "geminiInteractionsProtocol")?)?;
    js.set(
        &config,
        "headers",
        &js.call(hooks, "endpointHeaders", &[js.get(&source, "headers")?])?,
    )?;
    provider(js, hooks, config, composed)
}

pub(super) fn plugin<J: Js>(js: J, hooks: &J::Value, options: J::Value) -> JsResult<J> {
    let runtime = js.call(hooks, "rust", &[])?;
    let explicit = js.has(&options, "id")? || js.has(&options, "defaultModel")?;
    let source = options.clone();
    let credential = js.function(move |_| {
        let key = js.get(&source, "apiKey")?;
        let function = js.type_of(&key) == Type::Function;
        let marked =
            function && js.has(&key, "kind")? && js.equal(&js.get(&key, "kind")?, &js.string("credential-source"));
        js.record(&[("function", js.boolean(function)), ("marked", js.boolean(marked))])
    })?;
    let composed = js.call(
        &runtime,
        "policy",
        &[
            js.string("gemini.runtimePlugin"),
            js.boolean(explicit),
            js.record(&[("credential", credential)])?,
        ],
    )?;
    let composed = js.truthy(&composed);
    let family = js.string("gemini");
    let id = if composed {
        default(js, js.get(&options, "id")?, || Ok(family.clone()))?
    } else {
        family.clone()
    };
    let routes = routes(js, &options, &id)?;
    let display = || default(js, js.get(&options, "displayName")?, || Ok(js.string("Gemini")));
    if !composed {
        let adapter = adapter(js, hooks, &options, false)?;
        return legacy(js, (id, display()?), routes, adapter);
    }
    let config = js.record(&[
        ("id", id),
        ("family", family),
        ("displayName", display()?),
        ("routes", routes.clone()),
    ])?;
    let model = js.get(&options, "defaultModel")?;
    if !js.is_undefined(&model) {
        let model = if js.type_of(&model) == Type::String {
            let input = js.record(&[("name", js.string("Gemini")), ("model", model), ("routes", routes)])?;
            freeze(
                js,
                js.call(&runtime, "policy", &[js.string("gemini.defaultModel"), input])?,
            )?
        } else {
            model
        };
        js.define(&config, "defaultModel", &model)?;
    }
    js.define(&config, "setup", &setup(js, hooks, options, adapter)?)?;
    js.call(hooks, "defineModelProviderPlugin", &[config])
}
