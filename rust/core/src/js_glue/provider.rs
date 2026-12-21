mod adapter;
mod anthropic;
mod antigravity;
mod antigravity_auth;
mod antigravity_http;
mod c1s_stream_fault;
mod catalog;
mod codex_adapter;
mod codex_browser;
mod codex_catalog;
mod codex_device;
mod codex_http;
mod codex_image_tool;
mod codex_leaf;
mod codex_media;
mod codex_oauth;
mod codex_refresh;
mod codex_standalone;
mod codex_store;
mod configuration;
mod configured_connection;
mod copilot_adapter;
mod copilot_bridge_http;
mod copilot_dual;
mod copilot_exchange;
mod copilot_factory;
mod copilot_flow;
mod copilot_http;
mod copilot_install;
mod copilot_leaf;
mod copilot_oauth;
mod copilot_router;
mod copilot_runtime;
mod copilot_store_io;
mod copilot_support;
mod copilot_surface;
mod copilot_token_cache;
mod credential_store;
mod embedding;
mod embedding_catalog;
mod errors;
mod field_fallback;
mod generation;
mod http_boundary;
mod http_surface;
mod http_surface_data;
mod http_surface_io;
mod http_surface_merge;
pub(super) mod install;
mod installed;
mod json_transport;
mod memory_credentials;
mod observation;
mod open;
pub(super) use open::operation::Operation;
mod request_slots;
mod resolving;
mod translator;
mod transport_config;
mod values;

use super::{Js, JsResult, promise::promise};

pub fn provider_bridge<J: Js>(js: J, method: &str, args: J::Value, hooks: J::Value) -> JsResult<J> {
    if matches!(method, "authUnion" | "authCredential" | "authScheme" | "authEffects") {
        return configuration::auth::auth(js, method, args, hooks);
    }
    if method == "fieldFallbackBind" {
        return field_fallback::bind(js, args, hooks);
    }
    if matches!(
        method,
        "antigravityValidate"
            | "antigravityMemoryStore"
            | "antigravityResolver"
            | "antigravityAuthorize"
            | "antigravityProject"
            | "antigravityRevision"
            | "antigravityLogin"
    ) {
        return antigravity_auth::dispatch(js, method, &args, hooks);
    }
    if matches!(
        method,
        "antigravityTask" | "antigravityRequestJson" | "antigravityAbortable"
    ) {
        return antigravity_http::dispatch(js, method, args, hooks);
    }
    match method {
        "httpAdapterList" => return adapter::call(js, "list", &args, &hooks),
        "httpAdapterResolve" => return adapter::call(js, "resolve", &args, &hooks),
        "httpAdapterPrepare" => return adapter::call(js, "prepare", &args, &hooks),
        "httpAdapterStream" => return adapter::call(js, "stream", &args, &hooks),
        _ => {}
    }
    dispatch(js, method, packet(js, method, &args)?, hooks)
}

fn dispatch<J: Js>(js: J, method: &str, args: [J::Value; 3], hooks: J::Value) -> JsResult<J> {
    match method {
        "anthropicAdapter" | "anthropicPlugin" => {
            let [options, _, _] = args;
            anthropic::dispatch(js, method, options, hooks)
        }
        "geminiAdapter" | "geminiPlugin" | "openAiAdapter" | "openAiPlugin" => {
            let [options, _, _] = args;
            generation::dispatch(js, method, options, hooks)
        }
        "openAiDual" => {
            let [state, _, _] = args;
            generation::dual::bind(js, &state, &hooks)
        }
        "antigravityBind" | "antigravityAdapter" | "antigravityPlugin" => {
            let [options, _, _] = args;
            antigravity::dispatch(js, method, options, hooks)
        }
        "codexStore" | "copilotStore" => {
            let [source, _, _] = args;
            credential_store::capture(js, method, source, &hooks)
        }
        "codexGetTokens" | "codexDeviceLogin" | "codexBrowserLogin" | "codexRefreshTokens" => {
            codex_oauth::dispatch(js, method, args, hooks)
        }
        "copilotBuild" => {
            let [options, captured, _] = args;
            copilot_adapter::build(js, options, captured, hooks)
        }
        _ => provider_auth_operation(js, method, args, hooks),
    }
}

fn provider_auth_operation<J: Js>(js: J, method: &str, args: [J::Value; 3], hooks: J::Value) -> JsResult<J> {
    let [first, _, _] = &args;
    match method {
        "codexRefreshWithOperation" => codex_refresh::refresh(js, first.clone(), hooks),
        "codexIssuer" | "codexClientId" | "codexFetch" | "codexReadText" | "codexReadJson" | "codexPositive"
        | "codexRequired" => codex_http::dispatch(js, method, args, hooks),
        "codexDeviceCode" | "codexDevicePoll" | "codexExchangeCode" | "codexAuthFile" => {
            codex_device::dispatch(js, method, args, hooks)
        }
        "codexAdapter"
        | "codexPlugin"
        | "codexBuild"
        | "codexAdapterPlan"
        | "codexAdapterOptions"
        | "codexLegacyAuth"
        | "codexRuntimeAuth" => codex_adapter::dispatch(js, method, args, hooks),
        "copilotTokenCache" => copilot_token_cache::create(js, first.clone(), hooks),
        "copilotExchangeSignal" => copilot_token_cache::signal(js, first, &hooks),
        "copilotDeviceCode" | "copilotDeviceLogin" => copilot_oauth::dispatch(js, method, args, hooks),
        "copilotAdapter" => copilot_surface::adapter(js, first.clone(), &hooks),
        "copilotSurface" => copilot_leaf::dispatch(js, args, &hooks),
        "codexSurface" => codex_leaf::dispatch(js, args, &hooks),
        "httpSurface" => http_surface::dispatch(js, args, &hooks),
        "c1sStreamFault" => c1s_stream_fault::restore(js, args, &hooks),
        "copilotPlugin" => copilot_surface::plugin(js, first.clone(), &hooks),
        "copilotCatalog" | "copilotPartitionCatalog" => copilot_surface::catalog(js, method, args, hooks),
        "providerMemoryAuth" | "providerMemoryCredentials" => {
            memory_credentials::store(js, method, first.clone(), hooks)
        }
        _ => provider_operation(js, method, args, hooks),
    }
}

fn provider_operation<J: Js>(js: J, method: &str, args: [J::Value; 3], hooks: J::Value) -> JsResult<J> {
    match method {
        "open" => open::open(js, args, hooks),
        "jsonTransport" => json_transport::json(js, args, hooks),
        "rawTransport" => json_transport::raw(js, args, hooks),
        "configuredPlan" => installed::compile(js, &args[0]),
        "configuredConnection" => configured_connection::connect(js, args, hooks),
        "catalogInit" | "catalogFailed" | "catalogResolve" => catalog::dispatch(js, method, args, hooks),
        "observeOperation" => {
            let [input, _, _] = args;
            observation::observe(js, input, hooks)
        }
        "translateBridge" => {
            let [translate, _, _] = args;
            translator::new(js, translate)
        }
        "transportLimits" => {
            let [connection, _, _] = args;
            transport_config::limits(js, connection, &hooks)
        }
        "connectionCapture" | "connectionMark" | "connectionMarked" => {
            transport_config::connection(js, method, args, &hooks)
        }
        method if method.starts_with("http") => http_boundary::dispatch(js, method, args, hooks),
        "resolve" => resolving::resolving(js, args, hooks),
        "logRecord" => {
            let [record, _, _] = args;
            log_record(js, &record)
        }
        "ownData" | "captureMethod" | "plainObject" | "identifier" | "snapshotJson" | "defineProtocol"
        | "isDefinedProtocol" | "resolveDialect" => configuration::data(js, method, args, &hooks),
        "sensitiveHeader" | "captureHeaderLayer" | "mergeHeaderLayers" | "configuredHeaderLayers" => {
            configuration::headers::headers(js, method, args, &hooks)
        }
        "copilotHttp" => copilot_http::http(js, args, hooks),
        "copilotHttpRequest" | "copilotReadResponse" => {
            let [request, _, _] = args;
            copilot_bridge_http::dispatch(js, method, request, hooks)
        }
        "copilotPolicy" | "copilotEffects" | "copilotOptions" | "copilotRehydrate" | "copilotTask"
        | "copilotEffect" | "copilotNumber" => copilot_runtime::dispatch(js, method, args, hooks),
        "copilotDual" => copilot_dual::build(js, args, hooks),
        "copilotProject" => {
            let [side, dialect, _] = args;
            copilot_dual::project(js, side, dialect, &hooks)
        }
        "copilotHttpFactory" => copilot_factory::register(js, &args[0], hooks),
        "createRuntimeProvider" => configuration::runtime::create(js, args, &hooks),
        "embeddingCatalogModel" | "embeddingResolveCatalogModel" => embedding_catalog::read(js, method, args, &hooks),
        method if method.starts_with("embedding") => embedding::dispatch(js, method, args, hooks),
        method if method.starts_with("configured") => configuration::adapter::adapter(js, method, args, &hooks),
        _ => Err(js.error("TypeError", "Unknown provider HTTP JavaScript bridge method")),
    }
}

fn log_record<J: Js>(js: J, raw: &J::Value) -> JsResult<J> {
    let timestamp = js.get_static(raw, "timestampMs")?;
    let record = js.object()?;
    js.copy_except(&record, raw, &["timestampMs"])?;
    let time = js.call(&js.new_instance("Date", &[timestamp])?, "toISOString", &[])?;
    js.set_static(&record, "timestamp", &time)?;
    Ok(record)
}

fn fuse<J: Js>(js: J, signals: &[J::Value]) -> JsResult<J> {
    let defined = signals
        .iter()
        .filter(|signal| !js.is_undefined(signal))
        .cloned()
        .collect::<Vec<_>>();
    js.call_static(&js.global_value("AbortSignal")?, "any", &[js.array(&defined)?])
}

pub(super) fn stopped<J: Js>(js: J, display_name: &J::Value) -> JsResult<J> {
    let message = js.call(
        &js.string(""),
        "concat",
        &[display_name.clone(), js.string(" stream consumer stopped")],
    )?;
    js.new_instance("Error", &[message])
}

fn task_options<J: Js>(js: J, signal: J::Value, display_name: &J::Value, hooks: J::Value) -> JsResult<J> {
    let helpers = hooks.clone();
    let provider_failure = js.function(move |[error, _, _]| errors::failure(js, &helpers, error))?;
    let rehydrate = js.function(move |[error, resolve, _]| errors::rehydrate(js, &hooks, &error, &resolve))?;
    js.record_static(&[
        ("signal", signal),
        ("settleAfterAbort", js.boolean(true)),
        ("consumerReturnReason", stopped(js, display_name)?),
        ("providerFailure", provider_failure),
        ("rehydrateError", rehydrate),
    ])
}

fn handler<J: Js>(
    js: J,
    callbacks: &J::Value,
    name: &str,
    callback: impl Fn([J::Value; 3]) -> JsResult<J> + 'static,
) -> JsResult<J, ()> {
    js.call_static(callbacks, "set", &[js.string(name), js.function(callback)?])?;
    Ok(())
}

fn packet<J: Js>(js: J, method: &str, args: &J::Value) -> JsResult<J, [J::Value; 3]> {
    // Host packets have fixed arity. Never probe absent slots on the array prototype.
    let count = match method {
        "copilotStore"
        | "copilotHttpFactory"
        | "copilotTokenCache"
        | "copilotAdapter"
        | "copilotPlugin"
        | "copilotExchangeSignal"
        | "copilotHttpRequest"
        | "copilotReadResponse"
        | "configuredPlan"
        | "transportLimits"
        | "observeOperation"
        | "translateBridge"
        | "logRecord"
        | "providerMemoryAuth"
        | "providerMemoryCredentials" => 1,
        "copilotBuild" | "copilotProject" | "copilotSurface" | "copilotDual" | "httpSurface" | "configuredInit" => 2,
        _ => 3,
    };
    Ok([
        js.get_static(args, "0")?,
        if count >= 2 {
            js.get_static(args, "1")?
        } else {
            js.undefined()
        },
        if count >= 3 {
            js.get_static(args, "2")?
        } else {
            js.undefined()
        },
    ])
}

// Only for SDK-owned immutable records produced without user input.
// The private module hooks own both the resolving capability and its result.
fn cached_default<J: Js>(
    js: J,
    hooks: &J::Value,
    name: &'static str,
    create: impl FnOnce() -> JsResult<J>,
) -> JsResult<J> {
    let prior = super::callback::slot(js, hooks, name)?;
    if !js.is_undefined(&prior) {
        return Ok(prior);
    }
    let value = create()?;
    js.set_static(hooks, name, &value)?;
    Ok(value)
}
