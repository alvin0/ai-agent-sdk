use super::cached_default;
use super::{
    copilot_token_cache::{self, Cache},
    generation::default,
};
use crate::js_glue::{
    Js, JsResult,
    callback::{bind_callback, bind_shared},
    promise::promise,
};
use std::{cell::Cell, rc::Rc};
use std::{collections::BTreeMap, slice::from_ref};

pub(super) fn build<J: Js>(js: J, options: J::Value, captured: J::Value, hooks: J::Value) -> JsResult<J> {
    let Capture {
        router,
        editor,
        secrets,
        limits,
        cache,
        local,
    } = capture(js, &options, &hooks)?;
    let key = js.opt_get_static(&js.get_static(&options, "dialect")?, "promptCacheKey")?;
    let session = default(js, key, || super::copilot_support::random_id(js))?;

    let observer = if js.is_undefined(&js.get_static(&options, "onEndpointDecision")?) {
        None
    } else {
        Some(js.get_static(&options, "onEndpointDecision")?)
    };
    let base = default(js, js.get_static(&options, "baseUrl")?, || {
        js.get_static(&hooks, "COPILOT_BASE_URL")
    })?;
    let mut config = BTreeMap::from([
        ("displayName".into(), js.get_static(&hooks, "COPILOT_DISPLAY_NAME")?),
        ("baseUrl".into(), base),
    ]);
    if !js.is_undefined(&js.get_static(&options, "allowInsecureHttp")?) {
        config.insert(
            "allowInsecureHttp".into(),
            js.get_static(&options, "allowInsecureHttp")?,
        );
    }
    let dialect = js.object()?;
    js.spread(&dialect, js.get_static(&options, "dialect")?)?;
    js.set_static(&dialect, "promptCacheKey", &session)?;
    config.insert("dialect".into(), dialect);
    let direct = Rc::new(Cell::new(false));
    let auth = dynamic_auth(
        js,
        &hooks,
        [captured, cache, secrets.clone(), editor],
        Resolver {
            local,
            direct: Rc::clone(&direct),
        },
    )?;
    config.insert("auth".into(), auth);
    attach_protocol(
        js,
        (&hooks, &options),
        &mut config,
        Route {
            router,
            observer,
            limits,
        },
    )?;
    finish(js, &hooks, (config, direct), [options, secrets])
}

struct Route<V> {
    router: Option<V>,
    observer: Option<V>,
    limits: V,
}

fn attach_protocol<J: Js>(
    js: J,
    (hooks, options): (&J::Value, &J::Value),
    config: &mut BTreeMap<String, J::Value>,
    Route {
        router,
        observer,
        limits,
    }: Route<J::Value>,
) -> JsResult<J, ()> {
    let fixed = !js.is_undefined(&js.get_static(options, "models")?);
    let protocol = if fixed && observer.is_none() && router.is_none() {
        static_protocol(js, hooks)?
    } else {
        let route = match router {
            Some(route) => route,
            None if observer.is_none() => super::copilot_router::private(js)?,
            None => self::router(js, hooks, js.undefined(), js.undefined())?,
        };
        if !fixed {
            config.insert(
                "discoverModels".into(),
                discovery(js, (hooks, options), [route.clone(), limits])?,
            );
        }
        dual(js, hooks, route, observer)?
    };
    config.insert("protocol".into(), protocol);
    if fixed {
        config.insert("models".into(), js.get_static(options, "models")?);
    }
    Ok(())
}

struct Capture<V> {
    router: Option<V>,
    editor: V,
    secrets: V,
    limits: V,
    cache: V,
    local: Option<Rc<Cache<V>>>,
}

fn capture<J: Js>(js: J, options: &J::Value, hooks: &J::Value) -> JsResult<J, Capture<J::Value>> {
    let overrides = js.get_static(options, "endpointOverrides")?;
    let extra = js.get_static(options, "responsesModelPrefixes")?;
    let router = if js.is_undefined(&overrides) && js.is_undefined(&extra) {
        None
    } else {
        Some(router(js, hooks, overrides, extra)?)
    };
    let headers = js.get_static(options, "editorHeaders")?;
    let editor = if js.is_undefined(&headers) {
        cached_default(js, hooks, "defaultEditor", || {
            super::copilot_leaf::editor_headers(js, &headers, hooks)
        })?
    } else {
        super::copilot_leaf::editor_headers(js, &headers, hooks)?
    };
    let secrets = super::copilot_support::secrets(js, hooks)?;
    let mut custom_limits = false;
    for name in [
        "maxCatalogBytes",
        "maxCatalogModels",
        "maxCatalogChunks",
        "catalogTimeoutMs",
        "allowInsecureHttp",
    ] {
        if !js.is_undefined(&js.get_static(options, name)?) {
            custom_limits = true;
            break;
        }
    }
    let limits = if custom_limits {
        super::copilot_leaf::catalog_limits(js, options, hooks)?
    } else {
        cached_default(js, hooks, "defaultCatalogLimits", || {
            super::copilot_leaf::catalog_limits(js, options, hooks)
        })?
    };
    let id = default(js, js.get_static(options, "id")?, || {
        js.get_static(hooks, "COPILOT_ROUTE_ID")
    })?;
    let supplied = js.get_static(options, "tokenCache")?;
    let (cache, local) = if js.is_undefined(&supplied) {
        let config = js.record_static(&[("providerId", id), ("editorHeaders", editor.clone())])?;
        js.spread(&config, js.call_static(hooks, "captureExchange", from_ref(options))?)?;
        let cache_hooks = js.get_object_static(hooks, "copilotTokenCacheHooks")?;
        let (state, local) = copilot_token_cache::prepare(js, config, cache_hooks)?;
        (state, Some(local))
    } else {
        (supplied, None)
    };
    Ok(Capture {
        router,
        editor,
        secrets,
        limits,
        cache,
        local,
    })
}

fn router<J: Js>(js: J, hooks: &J::Value, overrides: J::Value, extra: J::Value) -> JsResult<J> {
    let overrides = default(js, overrides, || js.object())?;
    let prefixes = js.get_static(hooks, "COPILOT_RESPONSES_MODEL_PREFIXES")?;
    let extra = default(js, extra, || js.array(&[]))?;
    let prefixes = crate::js_glue::iterable::collect(js, &prefixes)?;
    let extra = crate::js_glue::iterable::collect(js, &extra)?;
    let combined = js.call_static(&prefixes, "concat", &[extra])?;
    js.call_static(
        hooks,
        "createCopilotEndpointRouter",
        &[js.record_static(&[("overrides", overrides), ("prefixes", combined)])?],
    )
}

fn dual<J: Js>(js: J, hooks: &J::Value, route: J::Value, observer: Option<J::Value>) -> JsResult<J> {
    let protocol = js.record_static(&[
        ("router", route),
        ("responses", js.get_static(hooks, "openAiResponsesProtocol")?),
        ("chat", js.get_static(hooks, "COPILOT_CHAT_PROTOCOL")?),
    ])?;
    if let Some(observer) = observer {
        js.set_static(&protocol, "onDecision", &observer)?;
    }
    js.call_static(hooks, "adapterDualProtocol", &[protocol])
}

// Static catalogs have no learning or endpoint observer. Share just the
// protocol methods, never a router's mutable model decisions or credentials.
fn static_protocol<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    let prior = super::values::own_data(js, hooks, js.string("staticDual"), false)?;
    if !js.is_undefined(&prior) {
        return Ok(prior);
    }
    let prefixes = js.get_static(hooks, "COPILOT_RESPONSES_MODEL_PREFIXES")?;
    let settings = super::values::json_value(js, js.record_static(&[("prefixes", prefixes)])?)?;
    let decide = js.function(move |[model, _, _]| {
        let decision = crate::provider_copilot::static_route(&settings, js.text(&model).as_deref().unwrap_or_default());
        super::values::js_value(js, &decision)
    })?;
    let protocol = dual(js, hooks, js.record_static(&[("decide", decide)])?, None)?;
    js.set_static(hooks, "staticDual", &protocol)?;
    Ok(protocol)
}

fn finish<J: Js>(
    js: J,
    hooks: &J::Value,
    (mut config, direct): (BTreeMap<String, J::Value>, Rc<Cell<bool>>),
    [options, secrets]: [J::Value; 2],
) -> JsResult<J> {
    let fields = js.call_static(hooks, "captureAdapter", from_ref(&options))?;
    for row in super::values::entries(js, fields)? {
        if let Some(key) = js.text(&js.get_static(&row, "0")?) {
            config.insert(key, js.get_static(&row, "1")?);
        }
    }
    config.insert("baseHeaders".into(), js.get_static(hooks, "COPILOT_TRANSPORT_HEADERS")?);
    let classify = default(
        js,
        super::values::own_data(js, hooks, js.string("classifyResponse"), false)?,
        || {
            let method = bind_callback(js, hooks, move |[hooks, status, detail]| {
                if js.numeric(&status) == Some(400.0)
                    && js
                        .text(&detail)
                        .is_some_and(|text| crate::provider_copilot::editor_complaint(&text))
                {
                    js.get_static(&js.get(&hooks, "COPILOT_ERROR_CODES")?, "EDITOR_HEADERS_MISSING")
                } else {
                    Ok(js.undefined())
                }
            })?;
            js.set_static(hooks, "classifyResponse", &method)?;
            Ok(method)
        },
    )?;
    config.insert("errorCode".into(), classify);
    config.insert(
        "fetch".into(),
        js.call_static(hooks, "copilotProviderFetch", &[options, secrets])?,
    );
    super::copilot_install::install(js, hooks, config, direct)
}

fn discovery<J: Js>(js: J, (hooks, options): (&J::Value, &J::Value), [router, limits]: [J::Value; 2]) -> JsResult<J> {
    let state = js.array(&[hooks.clone(), options.clone(), router, limits])?;
    bind_shared(js, "discover", &state, |js, [state, context, _]| {
        promise(js, |scope| async move {
            let hooks = js.get_static(&state, "0")?;
            let options = js.get_static(&state, "1")?;
            let fetch = default(js, js.get_static(&options, "fetch")?, || js.global_value("fetch"))?;
            let snapshot = scope
                .wait_result(super::copilot_surface::catalog(
                    js,
                    "copilotCatalog",
                    [context, js.get_static(&state, "3")?, fetch],
                    js.get_static(&hooks, "discoveryHooks")?,
                ))
                .await?;
            let models = js.get_static(&snapshot, "generation")?;
            js.call_static(&js.get_static(&state, "2")?, "learn", &[models])?;
            let project = js.entry("projectModel", |js, [entry, _, _]| js.get_static(&entry, "model"))?;
            js.call_static(&js.get_static(&snapshot, "generation")?, "map", &[project])
        })
    })
}

struct Resolver<V> {
    local: Option<Rc<Cache<V>>>,
    direct: Rc<Cell<bool>>,
}

fn dynamic_auth<J: Js>(
    js: J,
    hooks: &J::Value,
    [captured, cache, secrets, editor]: [J::Value; 4],
    Resolver { local, direct }: Resolver<J::Value>,
) -> JsResult<J> {
    let state = js.record_static(&[
        ("hooks", hooks.clone()),
        ("captured", captured),
        ("cache", cache),
        ("secrets", secrets),
        ("editor", editor),
    ])?;
    let resolve = bind_callback(js, &state, move |[state, input, context]| {
        let local = local.clone();
        let configured = direct.get();
        promise(js, |scope| async move {
            // The internal HTTP admission calls this resolver directly. A
            // separately loaded runtime uses the public dynamic auth contract.
            let (signal, context) = if configured {
                let signal = direct_signal(js, input)?;
                (signal, context)
            } else {
                (js.get_static(&input, "signal")?, js.get_static(&input, "context")?)
            };
            let hooks = js.get_static(&state, "hooks")?;
            let logger = default(js, js.opt_get_static(&context, "logger")?, || {
                js.get_static(&hooks, "NULL_LOGGER")
            })?;
            let operation = js.record_static(&[("signal", signal), ("logger", logger)])?;
            let snapshot = super::copilot_store_io::snapshot(
                js,
                &scope,
                [js.get_static(&state, "captured")?, operation.clone()],
                &hooks,
            )
            .await?;
            let github = super::copilot_router::require_token(
                js,
                &js.get_static(&snapshot, "file")?,
                js.get_static(&snapshot, "label")?,
                &hooks,
            )?;
            let secrets = js.get_static(&state, "secrets")?;
            js.call_static(
                &secrets,
                "remember",
                &[js.string("github"), js.get_static(&github, "token")?],
            )?;
            let cache = js.get_static(&state, "cache")?;
            let pending = if let Some(local) = local {
                copilot_token_cache::admit(js, &local, cache, [snapshot, operation, context])
            } else {
                js.call_static(&cache, "acquire", &[snapshot, operation, context])
            };
            let api = scope.wait_result(pending).await?;
            js.call_static(&secrets, "remember", &[js.string("api"), js.get_static(&api, "token")?])?;
            headers(js, state, api)
        })
    })?;
    js.record_static(&[("kind", js.string("dynamic")), ("resolve", resolve)])
}

fn direct_signal<J: Js>(js: J, input: J::Value) -> JsResult<J> {
    if js.nullish(&input) {
        js.get_static(&js.new_instance("AbortController", &[])?, "signal")
    } else {
        Ok(input)
    }
}

fn headers<J: Js>(js: J, state: J::Value, api: J::Value) -> JsResult<J> {
    let editor = js.get_static(&state, "editor")?;
    let auth = js.call_static(&js.string("Bearer "), "concat", &[js.get_static(&api, "token")?])?;
    js.record_static(&[
        ("authorization", auth),
        ("editor-version", js.get_static(&editor, "editorVersion")?),
        ("editor-plugin-version", js.get_static(&editor, "editorPluginVersion")?),
        ("x-request-id", super::copilot_support::random_id(js)?),
    ])
}
