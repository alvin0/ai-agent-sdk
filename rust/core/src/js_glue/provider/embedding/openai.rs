mod response;

use super::{Adapter, Attempt, null_logger, optional, plugin_setup, request};
use crate::js_glue::{
    Js, JsResult, Type,
    callback::callback_with,
    promise::{Scope, promise},
    provider::values::freeze,
};
use std::slice::from_ref;

pub(super) fn capture<J: Js>(js: J, hooks: &J::Value, options: J::Value) -> JsResult<J> {
    let headers = js.get(&options, "headers")?;
    let account = js.object()?;
    for (source, name) in [("organization", "openai-organization"), ("project", "openai-project")] {
        if !js.is_undefined(&js.get(&options, source)?) {
            js.set(&account, name, &js.get(&options, source)?)?;
        }
    }
    let headers = js.call(hooks, "endpointHeaders", &[headers, account])?;
    let mut base = js.get(&options, "baseUrl")?;
    if js.nullish(&base) {
        base = js.get(hooks, "defaultBaseUrl")?;
    }
    let base = js.call(hooks, "policy", &[js.string("embeddingBase"), base])?;
    let models = js.get(&options, "models")?;
    let models = if js.nullish(&models) {
        js.array(&[])?
    } else {
        js.call(&js.global_value("Array")?, "from", &[models])?
    };
    let models = freeze(js, models)?;
    let retry = js.call(
        hooks,
        "resolveRetryPolicy",
        &[
            js.get(&options, "retryPolicy")?,
            js.string("openAiEmbedding.retryPolicy"),
        ],
    )?;
    js.record(&[
        ("options", options),
        ("baseUrl", base),
        ("headers", headers),
        ("models", models),
        ("retryPolicy", retry),
    ])
}

pub(super) fn profile<J: Js>(js: J, hooks: &J::Value, model: J::Value, request: J::Value) -> JsResult<J> {
    let base = js.call(hooks, "defaultEmbeddingProfile", &[model.clone(), request])?;
    let profile = js.object()?;
    js.spread(&profile, base.clone())?;
    let identity = if supports(js, &model, "compatibilityIdentity")? {
        js.get(&js.get(&model, "compatibilityIdentity")?, "value")?
    } else {
        js.call(
            hooks,
            "policy",
            &[js.string("embeddingIdentity"), js.get(&model, "id")?],
        )?
    };
    js.set(&profile, "compatibilityIdentity", &identity)?;
    let normalization = if supports(js, &model, "normalization")? {
        js.get(&js.get(&model, "normalization")?, "value")?
    } else {
        js.get(&base, "normalization")?
    };
    js.set(&profile, "normalization", &normalization)?;
    freeze(js, profile)
}

fn supports<J: Js>(js: J, model: &J::Value, field: &str) -> JsResult<J, bool> {
    Ok(js.equal(&js.get(&js.get(model, field)?, "state")?, &js.string("supported")))
}

pub(super) async fn connect<J: Js>(
    adapter: &Adapter<J>,
    scope: &Scope<J>,
    [provider, signal, context]: [J::Value; 3],
) -> JsResult<J> {
    let js = adapter.js;
    let hooks = &adapter.hooks;
    let options = js.get(&adapter.state, "options")?;
    let input = js.record(&[("provider", provider)])?;
    if !js.is_undefined(&js.opt_get(&context, "agentId")?) {
        js.define(&input, "agentId", &js.get(&context, "agentId")?)?;
    }
    optional(js, &input, "signal", signal.clone())?;
    let extra = js.invoke(&js.get(&adapter.state, "headers")?, &js.undefined(), &[input])?;
    let token = credentials(js, scope, hooks, [js.get(&options, "apiKey")?, signal, context]).await?;
    let headers = js.object()?;
    js.spread(&headers, extra)?;
    js.set(&headers, "authorization", &token)?;
    let connection = js.record(&[
        ("baseUrl", js.get(&adapter.state, "baseUrl")?),
        ("headers", freeze(js, headers.clone())?),
        (
            "sensitiveHeaderNames",
            freeze(js, js.call(&js.global_value("Object")?, "keys", &[headers])?)?,
        ),
        ("models", js.get(&adapter.state, "models")?),
        ("retryPolicy", js.get(&adapter.state, "retryPolicy")?),
    ])?;
    for name in [
        "allowInsecureHttp",
        "requestTimeoutMs",
        "maxRequestBytes",
        "maxResponseBytes",
        "maxResponseChunks",
        "maxErrorBodyBytes",
        "requestLoggerTimeoutMs",
        "fetch",
    ] {
        if !js.is_undefined(&js.get(&options, name)?) {
            js.define(&connection, name, &js.get(&options, name)?)?;
        }
    }
    freeze(js, connection)
}

async fn credentials<J: Js>(
    js: J,
    scope: &Scope<J>,
    hooks: &J::Value,
    [api_key, signal, context]: [J::Value; 3],
) -> JsResult<J> {
    if js.type_of(&api_key) == Type::String {
        let credential = js.call(hooks, "policy", &[js.string("embeddingCredential"), api_key])?;
        scope.checkpoint().await?;
        return Ok(credential);
    }
    let result = js.object()?;
    let captured = result.clone();
    let runtime = js.call(hooks, "openAiRuntime", &[])?;
    let callback_signal = signal.clone();
    let hooks_value = hooks.clone();
    let invoke = js.function(move |_| {
        let signal = if js.nullish(&callback_signal) {
            let mut signal = js.get(&hooks_value, "neverAborted")?;
            if js.is_undefined(&signal) {
                signal = js.get(&js.new_instance("AbortController", &[])?, "signal")?;
                js.set(&hooks_value, "neverAborted", &signal)?;
            }
            signal
        } else {
            callback_signal.clone()
        };
        let mut logger = js.opt_get(&context, "logger")?;
        if js.nullish(&logger) {
            logger = null_logger(js, &hooks_value)?;
        }
        let invocation = js.record(&[("signal", signal), ("logger", logger)])?;
        let pending = js.call(&api_key, "resolve", &[invocation]);
        let captured = captured.clone();
        promise(js, move |scope| async move {
            let value = scope.wait_result(pending).await?;
            js.set(&captured, "value", &value)?;
            Ok(js.null())
        })
    })?;
    let callbacks = js.new_instance("Map", &[])?;
    js.call(&callbacks, "set", &[js.string("credential"), invoke])?;
    let input = js.record(&[
        ("operation", js.string("providerCallback")),
        ("name", js.string("credential")),
    ])?;
    let host = js.record(&[("callbacks", callbacks)])?;
    scope
        .wait_result(Ok(js.call(&runtime, "endpointTask", &[input, host, signal])?))
        .await?;
    let value = js.get(&result, "value")?;
    let value = if js.nullish(&value) { js.null() } else { value };
    let credential = js.call(hooks, "policy", &[js.string("embeddingCredential"), value])?;
    scope.checkpoint().await?;
    Ok(credential)
}

fn wire_text<J: Js>(js: J, regex: &J::Value, text: J::Value) -> JsResult<J> {
    if !js.truthy(&js.call(regex, "test", from_ref(&text))?) {
        return Ok(text);
    }
    let length = js.numeric(&js.get(&text, "length")?).unwrap_or_default();
    let mut offset = 0.0;
    let mut units = Vec::new();
    while offset < length {
        units.push(js.call(&text, "charCodeAt", &[js.number(offset)])?);
        offset += 1.0;
    }
    js.array(&units)
}

fn wire_items<J: Js>(js: J, regex: &J::Value, batch: &J::Value) -> JsResult<J> {
    let part = callback_with(js, regex, |js, regex, args| {
        let part = args.first().cloned().unwrap_or_else(|| js.undefined());
        js.record(&[
            ("type", js.get(&part, "type")?),
            ("text", wire_text(js, &regex, js.get(&part, "text")?)?),
        ])
    })?;
    let item = callback_with(js, &part, |js, part, args| {
        let item = args.first().cloned().unwrap_or_else(|| js.undefined());
        let parts = js.call(&js.get(&item, "contentParts")?, "map", &[part])?;
        js.record(&[("contentParts", parts)])
    })?;
    js.call(&js.get(batch, "items")?, "map", &[item])
}

pub(super) async fn send<J: Js>(
    js: J,
    scope: &Scope<J>,
    hooks: &J::Value,
    Attempt {
        connection,
        model,
        batch,
        context,
        ..
    }: Attempt<J>,
) -> JsResult<J> {
    let regex = js.new_instance("RegExp", &[js.string(r"[\uD800-\uDFFF]"), js.string("u")])?;
    let input = js.record(&[
        ("model", wire_text(js, &regex, js.get(&batch, "model")?)?),
        ("items", wire_items(js, &regex, &batch)?),
        ("truncation", js.get(&batch, "truncation")?),
        ("dimensions", js.get(&batch, "dimensions")?),
        ("supportsDimensions", js.boolean(supports(js, &model, "dimensions")?)),
    ])?;
    let wire = js.call(
        hooks,
        "policy",
        &[js.string("embeddingBody"), input, js.object()?, batch.clone()],
    )?;
    let accept = js.get(&wire, "accept")?;
    let connection = js.call(
        hooks,
        "captureTransportConnection",
        &[connection, request::headers(js, accept.clone())?],
    )?;
    let body = request::body(js, None, js.get(&wire, "encoded")?)?;
    let received = request::send(
        js,
        scope,
        hooks,
        request::Input {
            batch: &batch,
            context,
            connection,
            path: js.get(&wire, "path")?,
            accept,
            body,
        },
    )
    .await?;
    response::decode(js, hooks, batch, received)
}

pub(super) fn plugin<J: Js>(js: J, hooks: &J::Value, options: J::Value) -> JsResult<J> {
    let id = js.get(&options, "id")?;
    let id = if js.nullish(&id) { js.string("openai") } else { id };
    let routes = js.get(&options, "routes")?;
    let routes = if js.nullish(&routes) {
        js.array(from_ref(&id))?
    } else {
        js.call(&js.global_value("Array")?, "from", &[routes])?
    };
    let routes = freeze(js, routes)?;
    let setup = callback_with(
        js,
        &js.array(&[js.get(hooks, "Adapter")?, options])?,
        |js, state, args| {
            let adapter = js.construct(&js.get(&state, "0")?, &[js.get(&state, "1")?])?;
            let setup = plugin_setup(js, &adapter)?;
            js.invoke(&setup, &js.undefined(), args)
        },
    )?;
    let definition = js.record(&[
        ("id", id),
        ("family", js.string("openai")),
        ("displayName", js.get(hooks, "displayName")?),
        ("routes", routes),
        ("setup", setup),
    ])?;
    js.call(hooks, "defineEmbeddingProviderPlugin", &[definition])
}
