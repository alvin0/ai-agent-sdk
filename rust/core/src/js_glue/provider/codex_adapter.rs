use super::{
    codex_refresh::policy,
    generation::{default, legacy, routes},
    values::{descriptor, freeze},
};
use crate::js_glue::{Js, JsResult, Type, callback::callback_with, promise::promise};
use std::slice::from_ref;

pub(super) fn dispatch<J: Js>(js: J, action: &str, args: [J::Value; 3], hooks: J::Value) -> JsResult<J> {
    let [options, second, third] = args;
    match action {
        "codexAdapter" => {
            let store = js.opt_get(&options, "authStore")?;
            let captured = js.call(&hooks, "captureCodexStore", &[store])?;
            let versioned = js.equal(&js.get(&captured, "kind")?, &js.string("versioned"));
            js.call(
                &hooks,
                if versioned {
                    "runtimeCodexAdapter"
                } else {
                    "legacyCodexAdapter"
                },
                &[options, captured],
            )
        }
        "codexPlugin" => plugin(js, options, &hooks),
        "codexBuild" => build(js, [options, second], &hooks, js.truthy(&third)),
        "codexAdapterPlan" => plan(js, &options, &hooks),
        "codexAdapterOptions" => settings(js, &options, &hooks),
        _ => authentication(js, [options, second, third], hooks, action == "codexRuntimeAuth"),
    }
}

fn plugin<J: Js>(js: J, options: J::Value, hooks: &J::Value) -> JsResult<J> {
    let store = js.get(&options, "authStore")?;
    let id = js.string("codex");
    let display = js.string("Codex");
    if js.type_of(&store) != Type::Object || !versioned_marker(js, &store)? {
        let routes = routes(js, &options, &id)?;
        let adapter = js.call(hooks, "legacyCodexAdapter", &[options])?;
        return legacy(js, (id, display), routes, adapter);
    }
    let id = if js.has(&options, "id")? && !js.is_undefined(&js.get(&options, "id")?) {
        js.get(&options, "id")?
    } else {
        id
    };
    let routes = routes(js, &options, &id)?;
    let config = js.record(&[
        ("id", id),
        ("family", js.string("codex")),
        ("displayName", display),
        ("routes", routes.clone()),
    ])?;
    if js.has(&options, "defaultModel")? {
        default_model(js, &options, &routes, &config)?;
    }
    let data = js.array(&[hooks.clone(), options])?;
    let setup = callback_with(js, &data, |js, data, args| {
        let registrar = args.first().cloned().unwrap_or_else(|| js.undefined());
        let adapter = js.call(&js.get(&data, "0")?, "runtimeCodexAdapter", &[js.get(&data, "1")?])?;
        let remove = js.call(&registrar, "registerAdapter", &[adapter])?;
        callback_with(js, &remove, |js, remove, _| {
            js.invoke(&remove, &js.undefined(), &[])?;
            Ok(js.undefined())
        })
    })?;
    js.define(&config, "setup", &setup)?;
    js.call(hooks, "defineModelProviderPlugin", &[config])
}

fn default_model<J: Js>(js: J, options: &J::Value, routes: &J::Value, config: &J::Value) -> JsResult<J, ()> {
    let model = js.get(options, "defaultModel")?;
    if js.is_undefined(&model) {
        return Ok(());
    }
    let model = if js.type_of(&model) == Type::String {
        if js.numeric(&js.get(routes, "length")?) != Some(1.0) {
            return Err(js.error("TypeError", "A string defaultModel requires exactly one Codex route"));
        }
        freeze(js, js.record(&[("provider", js.get(routes, "0")?), ("id", model)])?)?
    } else {
        model
    };
    js.set(config, "defaultModel", &model)
}

pub(super) fn versioned_marker<J: Js>(js: J, store: &J::Value) -> JsResult<J, bool> {
    let marker = descriptor(js, store, js.string("kind"))?;
    Ok(!js.is_undefined(&marker)
        && js.has(&marker, "value")?
        && js.equal(&js.get(&marker, "value")?, &js.string("credential-store")))
}

fn build<J: Js>(js: J, [options, captured]: [J::Value; 2], hooks: &J::Value, versioned: bool) -> JsResult<J> {
    let kind = if versioned { "versioned" } else { "legacy" };
    if !js.equal(&js.get(&captured, "kind")?, &js.string(kind)) {
        let message = if versioned {
            "Codex runtime authStore must be a versioned credential store"
        } else {
            "Codex legacy adapter requires a read/write auth store"
        };
        return Err(js.error("TypeError", message));
    }
    let store = js.get(&captured, "store")?;
    let plan = js.call(hooks, "adapterPlan", from_ref(&options))?;
    let key = js.get(&plan, "promptCacheKey")?;
    let client_version = js.get(&plan, "clientVersion")?;
    let limits = js.get(&plan, "catalogLimits")?;
    let dialect = js.get(&plan, "dialect")?;
    let describe = js.call(
        hooks,
        "createModelContextPolicy",
        &[
            js.object()?,
            js.get(&options, "models")?,
            js.get(&options, "defaultContextWindow")?,
        ],
    )?;
    let protocol = js.get(hooks, "openAiResponsesProtocol")?;
    let auth = js.call(
        hooks,
        if versioned { "runtimeAuth" } else { "legacyAuth" },
        &[options.clone(), store, key],
    )?;
    let config = js.record(&[
        ("describeModel", describe),
        ("displayName", js.string("Codex")),
        ("protocol", protocol),
        ("dialect", dialect),
        ("auth", auth),
    ])?;
    if js.is_undefined(&js.get(&options, "models")?) {
        let data = js.array(&[hooks.clone(), options.clone(), client_version, limits])?;
        let discover = callback_with(js, &data, move |js, data, args| {
            let context = args.first().cloned().unwrap_or_else(|| js.undefined());
            discover(js, &data, context, versioned)
        })?;
        js.define(&config, "discoverModels", &discover)?;
    } else {
        js.define(&config, "models", &js.get(&options, "models")?)?;
    }
    js.spread(&config, js.call(hooks, "adapterOptions", &[options])?)?;
    js.call(
        hooks,
        if versioned {
            "createRuntimeHttpProvider"
        } else {
            "createHttpProvider"
        },
        &[config],
    )
}

fn discover<J: Js>(js: J, data: &J::Value, context: J::Value, versioned: bool) -> JsResult<J> {
    let input = if versioned {
        let href = js.get(&js.get(&context, "baseUrl")?, "href")?;
        let re = js.new_instance("RegExp", &[js.string("/+$")])?;
        let base = js.call(&href, "replace", &[re, js.string("")])?;
        let input = js.record(&[
            ("baseUrl", base),
            ("headers", js.get(&context, "headers")?),
            ("signal", js.get(&context, "signal")?),
            ("provider", js.get(&context, "provider")?),
        ])?;
        if !js.is_undefined(&js.get(&context, "context")?) {
            js.define(&input, "context", &js.get(&context, "context")?)?;
        }
        input
    } else {
        context
    };
    let options = js.get(data, "1")?;
    let fetch = default(js, js.get(&options, "fetch")?, || js.global_value("fetch"))?;
    js.call(
        &js.get(data, "0")?,
        "discoverCodexModels",
        &[input, js.get(data, "2")?, js.get(data, "3")?, fetch],
    )
}

fn option_effect<J: Js>(js: J, options: &J::Value) -> JsResult<J> {
    callback_with(js, options, |js, source, args| {
        let key = args.first().cloned().unwrap_or_else(|| js.undefined());
        let name = js.text(&key).unwrap_or_default();
        js.get(&source, &name)
    })
}

fn plan<J: Js>(js: J, options: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let option = option_effect(js, options)?;
    let random = js.function(move |_| {
        let uuid = js.opt_call(&js.global_value("crypto")?, "randomUUID", &[])?;
        default(js, uuid, || {
            let now = js.call(&js.global_value("Date")?, "now", &[])?;
            let radix = js.get(&js.get(&js.global_value("Number")?, "prototype")?, "toString")?;
            let suffix = js.invoke(&radix, &now, &[js.number(36.0)])?;
            js.call(&js.string("sdk-"), "concat", &[suffix])
        })
    })?;
    let effects = js.record(&[("option", option), ("randomId", random)])?;
    policy((js, hooks), "adapter", js.null(), Some(effects))
}

fn settings<J: Js>(js: J, options: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let effects = js.record(&[("option", option_effect(js, options)?)])?;
    let defaults = policy((js, hooks), "adapterDefaults", js.null(), Some(effects))?;
    let config = js.object()?;
    js.spread(&config, defaults)?;
    for field in [
        "streamIdleTimeoutMs",
        "catalogTtlMs",
        "catalogStaleTtlMs",
        "catalogFailureBackoffMs",
        "requestTimeoutMs",
        "maxRequestBytes",
        "maxResponseBytes",
        "maxResponseChunks",
        "maxSseEvents",
        "maxSseEventChars",
        "maxErrorBodyBytes",
        "requestLoggerTimeoutMs",
        "retryPolicy",
        "requestLogger",
        "responseLogger",
    ] {
        js.set(&config, field, &js.get(options, field)?)?;
    }
    let base = js.get(hooks, "base")?;
    let media = js.record(&[
        (
            "baseUrl",
            default(js, js.get(options, "baseUrl")?, || Ok(base.clone()))?,
        ),
        ("officialBaseUrl", base),
    ])?;
    if !js.is_undefined(&js.get(options, "fetch")?) {
        js.define(&media, "fetch", &js.get(options, "fetch")?)?;
    }
    let fetch = js.call(hooks, "codexResponseMediaFetch", &[media])?;
    js.set(&config, "fetch", &fetch)?;
    Ok(config)
}

fn authentication<J: Js>(js: J, [options, store, key]: [J::Value; 3], hooks: J::Value, versioned: bool) -> JsResult<J> {
    let data = js.record(&[("options", options), ("store", store), ("key", key), ("hooks", hooks)])?;
    let resolve = callback_with(js, &data, move |js, data, args| {
        let first = args.first().cloned().unwrap_or_else(|| js.undefined());
        let second = args.get(1).cloned().unwrap_or_else(|| js.undefined());
        resolve_auth(js, data, [first, second], versioned)
    })?;
    js.record(&[("kind", js.string("dynamic")), ("resolve", resolve)])
}

fn resolve_auth<J: Js>(js: J, data: J::Value, [first, second]: [J::Value; 2], versioned: bool) -> JsResult<J> {
    promise(js, |scope| async move {
        let hooks = js.get(&data, "hooks")?;
        let store = js.get(&data, "store")?;
        let (provider, context, signal, operation) = if versioned {
            let provider = js.get(&first, "provider")?;
            let signal = js.get(&first, "signal")?;
            let context = js.get(&first, "context")?;
            let logger = default(js, js.opt_get(&context, "logger")?, || js.get(&hooks, "NULL_LOGGER"))?;
            let operation = js.record(&[("signal", signal.clone()), ("logger", logger)])?;
            (provider, context, signal, operation)
        } else {
            (js.string("codex"), second, first, js.undefined())
        };
        let record = scope
            .wait_result(if versioned {
                js.call(&store, "read", from_ref(&operation))
            } else {
                js.call(&store, "read", &[])
            })
            .await?;
        let file = if versioned {
            js.opt_get(&record, "value")?
        } else {
            record.clone()
        };
        let label = js.get(&store, if versioned { "label" } else { "location" })?;
        let initial = js.call(&hooks, "requireTokens", &[file.clone(), label])?;
        let options = js.get(&data, "options")?;
        let tokens = if !js.is_undefined(&file) && js.truthy(&js.call(&hooks, "shouldRefresh", from_ref(&file))?) {
            let frame = js.record(&[
                ("data", data.clone()),
                ("signal", signal),
                ("operation", operation),
                ("file", file),
                ("record", record),
            ])?;
            let refresh = callback_with(js, &frame, move |js, frame, _| refresh_auth(js, &frame, versioned))?;
            scope
                .wait_result(js.call(
                    &hooks,
                    "observeCredentialOperation",
                    &[context, provider, js.string("refresh"), refresh],
                ))
                .await?
        } else {
            initial
        };
        let field = option_effect(js, &tokens)?;
        let originator = callback_with(js, &options, |js, options, _| js.get(&options, "originator"))?;
        let effects = js.record(&[("field", field), ("originator", originator)])?;
        policy((js, &hooks), "authHeaders", js.get(&data, "key")?, Some(effects))
    })
}

fn refresh_auth<J: Js>(js: J, frame: &J::Value, versioned: bool) -> JsResult<J> {
    let data = js.get(frame, "data")?;
    let hooks = js.get(&data, "hooks")?;
    let store = js.get(&data, "store")?;
    let oauth = js.get(&js.get(&data, "options")?, "oauth")?;
    let oauth = default(js, oauth, || js.object())?;
    if !versioned {
        return js.call(&hooks, "refreshCodexTokens", &[store, oauth]);
    }
    let options = js.object()?;
    js.spread(&options, oauth)?;
    js.set(&options, "signal", &js.get(frame, "signal")?)?;
    let snapshot = js.record(&[
        ("file", js.get(frame, "file")?),
        ("revision", js.get(&js.get(frame, "record")?, "revision")?),
    ])?;
    js.call(
        &hooks,
        "refreshCodexTokensWithOperation",
        &[store, options, js.get(frame, "operation")?, snapshot],
    )
}
