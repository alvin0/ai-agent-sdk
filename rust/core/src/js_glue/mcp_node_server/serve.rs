//! Stdio serving and the node:http adapter for preferred Web-standard MCP servers.

use super::super::{Js, JsResult, Type, callback::callback_with};
use super::{arg, hook, policy};

const FACTORY: &str = "ai-agent-sdk.mcp-web-server.factory.v1";
const FAMILY: &str = "mcp-stdio-server";

/// `serveSdkMcpStdio(options, serveOptions)`: the advanced stdio entry.
pub(super) fn sdk_stdio<J: Js>(js: J, hooks: &J::Value, options: J::Value, serve: J::Value) -> JsResult<J> {
    let state = js.record(&[("hooks", hooks.clone()), ("options", options)])?;
    let create = callback_with(js, &state, |js, state, args| {
        let options = js.object()?;
        js.spread(&options, js.get(&state, "options")?)?;
        js.set(&options, "integrationFamily", &js.string(FAMILY))?;
        hook(
            js,
            &js.get(&state, "hooks")?,
            "createSdkMcpServer",
            &[options, arg(js, args, 0)],
        )
    })?;
    hook(js, hooks, "serveStdio", &[create, serve])
}

/// `serveMcpStdio(server, options)`: an inert server over stdio with bounded, idempotent close.
pub(super) fn stdio<J: Js>(js: J, hooks: &J::Value, server: J::Value, options: J::Value) -> JsResult<J> {
    let options = if js.is_undefined(&options) {
        js.object()?
    } else {
        options
    };
    let factory = factory(js, &server)?;
    let requested = js.get(&options, "closeTimeoutMs")?;
    let requested = if js.nullish(&requested) {
        js.get(&js.get(hooks, "MCP_NODE_SERVER_DEFAULTS")?, "closeTimeoutMs")?
    } else {
        requested
    };
    let timeout = policy(js, hooks, "mcpServer.timeout", js.record(&[("timeoutMs", requested)])?)?;
    let logger = js.get(&options, "logger")?;
    let inner = js.construct(&js.get(hooks, "StdioServerTransport")?, &[])?;
    let transport = js.construct(&js.get(hooks, "ObservedStdioTransport")?, &[inner, logger.clone()])?;
    let create = callback_with(js, &factory, |js, factory, args| {
        js.invoke(&factory, &js.undefined(), &[arg(js, args, 0), js.string(FAMILY)])
    })?;
    let serve = js.record(&[("transport", transport.clone())])?;
    let upstream = hook(js, hooks, "serveStdio", &[create, serve])?;
    let close = super::close::reported(js, hooks, [upstream, transport, timeout, logger])?;
    js.call(
        &js.global_value("Object")?,
        "freeze",
        &[js.record(&[("close", close)])?],
    )
}

/// `toNodeMcpHandler(server)`.
pub(super) fn node_handler<J: Js>(js: J, hooks: &J::Value, server: J::Value) -> JsResult<J> {
    if js.type_of(&js.opt_get(&server, "handle")?) != Type::Function {
        return Err(js.error("TypeError", "Invalid MCP Web server"));
    }
    let fetch = callback_with(js, &server, |js, server, args| {
        js.call(&server, "handle", &[arg(js, args, 0)])
    })?;
    hook(js, hooks, "toNodeHandler", &[js.record(&[("fetch", fetch)])?])
}

/// The internal factory a `createMcpServer` server carries under its registered symbol.
fn factory<J: Js>(js: J, server: &J::Value) -> JsResult<J> {
    let kind = js.type_of(server);
    if kind != Type::Function && (kind != Type::Object || js.nullish(server)) {
        return Err(js.error("TypeError", "Invalid MCP Web server"));
    }
    let key = js.call(&js.global_value("Symbol")?, "for", &[js.string(FACTORY)])?;
    let object = js.global_value("Object")?;
    let descriptor = js.call(&object, "getOwnPropertyDescriptor", &[server.clone(), key])?;
    let valid = !js.is_undefined(&descriptor)
        && js.has(&descriptor, "value")?
        && js.type_of(&js.get(&descriptor, "value")?) == Type::Function;
    if !valid {
        return Err(js.error(
            "TypeError",
            "serveMcpStdio requires a server created by createMcpServer",
        ));
    }
    js.get(&descriptor, "value")
}
