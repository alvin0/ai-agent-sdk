use super::{Js, JsResult, callback_with, invoke};
use crate::js_glue::{Type, promise::promise};
use std::slice::from_ref;

pub(super) fn create<J: Js>(js: J, options: &J::Value, hooks: J::Value) -> JsResult<J> {
    let security = invoke(js, &hooks, "snapshotHttpSecurityOptions", from_ref(options))?;
    let url = invoke(
        js,
        &hooks,
        "validateHttpEndpoint",
        &[js.get(options, "url")?, security.clone()],
    )?;
    let fields = [
        "url",
        "fetch",
        "headers",
        "transport",
        "legacySse",
        "allowedOrigins",
        "requireHttps",
        "allowPrivateNetwork",
        "allowRedirects",
        "validateEndpoint",
        "maxTransportBytes",
    ];
    let capture = js.object()?;
    for key in fields {
        js.set(&capture, key, &js.get(options, key)?)?;
    }
    let lifecycle = js.object()?;
    js.copy_except(&lifecycle, options, &fields)?;
    let legacy = js.get(&capture, "legacySse")?;
    let state = js.record(&[
        ("options", capture),
        ("security", security),
        ("url", url),
        ("hooks", hooks.clone()),
    ])?;
    let primary = callback_with(js, &state, |js, state, _| transport(js, &state, false))?;
    let auth = authentication(js, &state)?;
    let runtime = js.record(&[("authenticationKind", js.string(auth))])?;
    if !js.equal(&legacy, &js.boolean(false)) {
        let fallback = callback_with(js, &state, |js, state, _| transport(js, &state, true))?;
        js.define(&runtime, "fallbackTransportFactory", &fallback)?;
    }
    js.define(&runtime, "integrationFamily", &js.string("mcp-http-client"))?;
    js.construct(&js.get(&hooks, "McpClientConnection")?, &[lifecycle, primary, runtime])
}

pub(super) fn connect<J: Js>(js: J, options: J::Value, hooks: J::Value) -> JsResult<J> {
    promise(js, |scope| async move {
        let connection = create(js, &options, hooks.clone())?;
        let result = scope.wait_result(js.call(&connection, "connect", &[])).await;
        let Err(error) = result else {
            return Ok(connection);
        };
        let cause = js.caught(error)?;
        let status = js.get(&js.get(&connection, "state")?, "status")?;
        let stage = invoke(js, &hooks, "connectionFailureStage", &[status])?;
        let cleanup = scope.wait_result(js.call(&connection, "closeWithReport", &[])).await?;
        let fault = invoke(
            js,
            &hooks,
            "mcpSupportError",
            &[
                js.string("MCP_CONNECT_FAILED"),
                stage.clone(),
                js.string("MCP connection startup failed"),
            ],
        )?;
        Err(js.throw(js.construct(&js.get(&hooks, "McpConnectionError")?, &[stage, fault, cleanup, cause])?))
    })
}

fn authentication<J: Js>(js: J, state: &J::Value) -> JsResult<J, &'static str> {
    let options = js.get(state, "options")?;
    let transport = js.get(&options, "transport")?;
    let provider = js.opt_get(&transport, "authProvider")?;
    let headers = invoke(
        js,
        &js.get(state, "hooks")?,
        "mergeHeaders",
        &[
            js.opt_get(&js.opt_get(&transport, "requestInit")?, "headers")?,
            js.get(&options, "headers")?,
        ],
    )?;
    if js.is_undefined(&provider) {
        let bearer = js.truthy(&js.call(&headers, "has", &[js.string("authorization")])?);
        return Ok(if bearer { "bearer" } else { "none" });
    }
    if js.type_of(&provider) != Type::Object {
        return Ok("bearer");
    }
    for key in [
        "clientInformation",
        "tokens",
        "saveTokens",
        "redirectToAuthorization",
        "saveCodeVerifier",
        "codeVerifier",
    ] {
        if js.type_of(&js.get(&provider, key)?) != Type::Function {
            return Ok("bearer");
        }
    }
    Ok("oauth")
}

fn transport<J: Js>(js: J, state: &J::Value, fallback: bool) -> JsResult<J> {
    let options = js.get(state, "options")?;
    let hooks = js.get(state, "hooks")?;
    let security = js.get(state, "security")?;
    let primary = js.get(&options, "transport")?;
    let url = js.get(state, "url")?;
    let (url, transport, class) = if fallback {
        let legacy = js.get(&options, "legacySse")?;
        let fallback_url = js.opt_get(&legacy, "url")?;
        let value = if js.nullish(&fallback_url) { url } else { fallback_url };
        let url = invoke(js, &hooks, "validateHttpEndpoint", &[value, security.clone()])?;
        (url, js.opt_get(&legacy, "transport")?, "SSEClientTransport")
    } else {
        (url, primary.clone(), "StreamableHTTPClientTransport")
    };
    let init = js.object()?;
    js.spread(&init, js.opt_get(&transport, "requestInit")?)?;
    let headers = js.get(&options, "headers")?;
    if !js.is_undefined(&headers) {
        let base = js.opt_get(&js.opt_get(&transport, "requestInit")?, "headers")?;
        js.set(&init, "headers", &invoke(js, &hooks, "mergeHeaders", &[base, headers])?)?;
    }
    let mut fetch = js.opt_get(&transport, "fetch")?;
    if fallback && js.nullish(&fetch) {
        fetch = js.opt_get(&primary, "fetch")?;
    }
    if js.nullish(&fetch) {
        fetch = js.get(&options, "fetch")?;
    }
    if js.nullish(&fetch) {
        fetch = js.global_value("fetch")?;
    }
    let fetch = invoke(js, &hooks, "createGuardedMcpFetch", &[fetch, security])?;
    let result = js.object()?;
    js.spread(&result, transport.clone())?;
    if fallback
        && js.is_undefined(&js.opt_get(&transport, "authProvider")?)
        && !js.is_undefined(&js.opt_get(&primary, "authProvider")?)
    {
        js.set(&result, "authProvider", &js.opt_get(&primary, "authProvider")?)?;
    }
    js.set(&result, "fetch", &fetch)?;
    let keys = js.call(&js.global_value("Object")?, "keys", from_ref(&init))?;
    if js.truthy(&js.get(&keys, "length")?) {
        js.set(&result, "requestInit", &init)?;
    }
    js.construct(&js.get(&hooks, class)?, &[url, result])
}
