use super::{Adapter, Attempt, null_logger, optional, plugin_setup, request};
use crate::js_glue::{Js, JsResult, Type, promise::Scope, provider::values::freeze};
use std::slice::from_ref;

fn runtime<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    js.call(hooks, "rust", &[])
}

fn policy<J: Js>(js: J, hooks: &J::Value, operation: &str, input: J::Value) -> JsResult<J> {
    js.call(
        &runtime(js, hooks)?,
        "policy",
        &[js.string(&format!("gemini.{operation}")), input],
    )
}

fn embedding_policy<J: Js>(js: J, hooks: &J::Value, operation: &str, input: J::Value) -> JsResult<J> {
    let constructor = js.get(hooks, "EmbeddingError")?;
    let error = js.function(move |[error, _, _]| {
        js.construct(
            &constructor,
            &[
                js.get(&error, "message")?,
                js.get(&error, "code")?,
                js.get(&error, "details")?,
            ],
        )
    })?;
    js.call(
        &runtime(js, hooks)?,
        "policy",
        &[js.string(&format!("gemini.{operation}")), input, js.object()?, error],
    )
}

pub(super) fn catalog<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    let models = policy(js, hooks, "embeddingCatalog", js.undefined())?;
    for model in js.elements(&models)? {
        freeze(js, js.get(&model, "dimensions")?)?;
        freeze(js, js.get(&model, "purposeHandling")?)?;
        freeze(js, model)?;
    }
    freeze(js, models)
}

pub(super) fn capture<J: Js>(js: J, hooks: &J::Value, options: J::Value) -> JsResult<J> {
    let captured = js.object()?;
    js.spread(&captured, options.clone())?;
    let captured = freeze(js, captured)?;
    let headers = js.call(hooks, "endpointHeaders", &[js.get(&options, "headers")?])?;
    let mut models = js.get(&options, "models")?;
    if js.nullish(&models) {
        models = js.get(hooks, "defaultModels")?;
    }
    let models = freeze(js, js.call(&js.global_value("Array")?, "from", &[models])?)?;
    let retry = js.call(
        hooks,
        "resolveRetryPolicy",
        &[js.get(&options, "retryPolicy")?, js.string("retryPolicy")],
    )?;
    js.record(&[
        ("options", captured),
        ("headers", headers),
        ("models", models),
        ("retryPolicy", retry),
    ])
}

pub(super) fn profile<J: Js>(js: J, hooks: &J::Value, model: J::Value, request: J::Value) -> JsResult<J> {
    let base = js.call(hooks, "defaultEmbeddingProfile", &[model.clone(), request.clone()])?;
    let profile = policy(
        js,
        hooks,
        "embeddingProfile",
        js.record(&[("model", model), ("request", request), ("base", base)])?,
    )?;
    let processing = js.get(&profile, "postProcessing")?;
    if !js.is_undefined(&processing) {
        freeze(js, processing)?;
    }
    freeze(js, profile)
}

pub(super) async fn connect<J: Js>(
    adapter: &Adapter<J>,
    scope: &Scope<J>,
    [provider, signal, context]: [J::Value; 3],
) -> JsResult<J> {
    let js = adapter.js;
    let hooks = &adapter.hooks;
    let options = js.get(&adapter.state, "options")?;
    let headers_fn = js.get(&adapter.state, "headers")?;
    let header_signal = signal.clone();
    let header_context = context.clone();
    let invoke = js.function(move |_| {
        let input = js.record(&[("provider", provider.clone())])?;
        if !js.is_undefined(&js.opt_get(&header_context, "agentId")?) {
            js.define(&input, "agentId", &js.get(&header_context, "agentId")?)?;
        }
        optional(js, &input, "signal", header_signal.clone())?;
        js.invoke(&headers_fn, &js.undefined(), &[input])
    })?;
    let extra = scope
        .wait_result(Ok(js.call(
            &runtime(js, hooks)?,
            "callback",
            &[js.string("geminiEmbeddingHeaders"), invoke],
        )?))
        .await?;
    let credentials = scope
        .wait_result(Ok(credential(
            js,
            hooks,
            [js.get(&options, "apiKey")?, signal, context],
        )?))
        .await?;
    let configuration = js.call(
        &runtime(js, hooks)?,
        "configuration",
        &[js.string("gemini.embeddingConnection"), options],
    )?;
    let connection = js.object()?;
    js.spread(&connection, configuration)?;
    let headers = js.object()?;
    js.spread(&headers, extra)?;
    js.spread(&headers, credentials)?;
    js.set(&connection, "headers", &freeze(js, headers)?)?;
    js.set(&connection, "models", &js.get(&adapter.state, "models")?)?;
    js.set(&connection, "retryPolicy", &js.get(&adapter.state, "retryPolicy")?)?;
    let headers = freeze(js, request::headers(js, js.string("application/json"))?)?;
    js.call(hooks, "captureTransportConnection", &[connection, headers])
}

fn credential<J: Js>(js: J, hooks: &J::Value, [api_key, signal, context]: [J::Value; 3]) -> JsResult<J> {
    let input = js.object()?;
    if js.type_of(&api_key) == Type::String {
        js.set(&input, "value", &api_key)?;
    }
    let capabilities = hooks.clone();
    let resolve = js.function(move |[_, bounded, _]| {
        let logger = js.opt_get(&context, "logger")?;
        let logger = if js.nullish(&logger) {
            null_logger(js, &capabilities)?
        } else {
            logger
        };
        js.call(
            &api_key,
            "resolve",
            &[js.record(&[("signal", bounded), ("logger", logger)])?],
        )
    })?;
    let callbacks = js.new_instance("Map", &[])?;
    js.call(&callbacks, "set", &[js.string("resolveCredential"), resolve])?;
    let host = js.record(&[("callbacks", callbacks)])?;
    js.call(
        &runtime(js, hooks)?,
        "run",
        &[js.string("gemini.credential"), input, host, signal],
    )
}

pub(super) async fn send<J: Js>(
    js: J,
    scope: &Scope<J>,
    hooks: &J::Value,
    Attempt {
        connection,
        model,
        profile,
        batch,
        context,
    }: Attempt<J>,
) -> JsResult<J> {
    let input = js.record(&[("batch", batch.clone()), ("model", model)])?;
    let wire = embedding_policy(js, hooks, "embeddingRequest", input)?;
    let body = js.get(&wire, "body")?;
    let encoded = js.stringify(body.clone())?;
    let body = request::body(js, Some(body), encoded)?;
    let received = request::send(
        js,
        scope,
        hooks,
        request::Input {
            batch: &batch,
            context,
            connection,
            path: js.get(&wire, "path")?,
            accept: js.string("application/json"),
            body,
        },
    )
    .await?;
    let input = js.record(&[("batch", batch.clone()), ("received", received)])?;
    let raw = embedding_policy(js, hooks, "embeddingResponse", input)?;
    js.call(hooks, "validateBatchResult", &[batch, raw.clone()])?;
    let result = policy(
        js,
        hooks,
        "embeddingNormalize",
        js.record(&[("result", raw), ("profile", profile)])?,
    )?;
    let vectors = js.get(&result, "vectors")?;
    for vector in js.elements(&vectors)? {
        freeze(js, js.get(&vector, "values")?)?;
        freeze(js, vector)?;
    }
    freeze(js, vectors)?;
    freeze(js, result)
}

pub(super) fn plugin<J: Js>(js: J, hooks: &J::Value, options: J::Value) -> JsResult<J> {
    let id = js.get(&options, "id")?;
    let id = if js.nullish(&id) {
        js.string("gemini-embedding")
    } else {
        id
    };
    let routes = js.get(&options, "routes")?;
    let routes = if js.nullish(&routes) {
        js.array(from_ref(&id))?
    } else {
        js.call(&js.global_value("Array")?, "from", &[routes])?
    };
    let routes = freeze(js, routes)?;
    let adapter = js.construct(&js.get(hooks, "Adapter")?, from_ref(&options))?;
    let definition = js.record(&[
        ("id", id),
        ("family", js.string("gemini")),
        ("displayName", js.get(hooks, "displayName")?),
        ("routes", routes.clone()),
    ])?;
    if !js.is_undefined(&js.get(&options, "defaultModel")?) {
        let model = if js.type_of(&js.get(&options, "defaultModel")?) == Type::String {
            freeze(
                js,
                policy(
                    js,
                    hooks,
                    "defaultModel",
                    js.record(&[
                        ("name", js.string("Gemini embedding")),
                        ("model", js.get(&options, "defaultModel")?),
                        ("routes", routes),
                    ])?,
                )?,
            )?
        } else {
            js.get(&options, "defaultModel")?
        };
        js.define(&definition, "defaultModel", &model)?;
    }
    js.define(&definition, "setup", &plugin_setup(js, &adapter)?)?;
    js.call(hooks, "defineEmbeddingProviderPlugin", &[definition])
}
