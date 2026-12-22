//! `serverGlue('surface', [action, inputs], hooks)`: the advanced MCP server — preferred state,
//! cached input schemas, export registration, per-request servers, the fetch handler and the
//! server's integration operations.

use super::{Js, JsResult};
use crate::js_glue::{
    Type,
    callback::{bind_callback, callback_with},
    promise::promise,
};

const INTEGRATION_HOST: &str = "@alvin0/ai-agent-sdk/companion-integration-host";

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let action = js.text(&js.get(args, "0")?).unwrap_or_default();
    let inputs = js.get(args, "1")?;
    let at = |index: &'static str| js.get_static(&inputs, index);
    match action.as_str() {
        "begin" => begin(js, &hooks, [at("0")?, at("1")?, at("2")?]),
        "errorCode" => error_code(js, &hooks, at("0")?),
        "child" => js.call(&integration(js, &hooks)?, "child", &[at("0")?, at("1")?]),
        "attachState" => js
            .call(&js.get(&hooks, "STATES")?, "set", &[at("0")?, at("1")?])
            .map(|_| js.undefined()),
        "copyState" => copy_state(js, &js.get(&hooks, "STATES")?, at("0")?, at("1")?),
        "state" => js.call(&js.get(&hooks, "STATES")?, "get", &[at("0")?]),
        "serverFactory" => server_factory(js, &hooks, at("0")?),
        "inputSchema" => input_schema(js, &hooks, at("0")?, at("1")?),
        "register" => super::surface_register::register(js, &hooks, &at("0")?, &at("1")?),
        "createServer" => create_server(js, &hooks, at("0")?, at("1")?),
        "createHandler" => create_handler(js, hooks.clone(), at("0")?, at("1")?),
        _ => Err(js.error("TypeError", "Unknown MCP server surface operation")),
    }
}

fn integration<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    let symbol = js.call(&js.global_value("Symbol")?, "for", &[js.string(INTEGRATION_HOST)])?;
    let host = js.call(
        &js.global_value("Reflect")?,
        "get",
        &[js.get(hooks, "ModelAdapter")?, symbol],
    )?;
    if !js.truthy(&host) {
        let message = "@alvin0/ai-agent-sdk-mcp-server requires the Core Rust integration host";
        return Err(js.error("Error", message));
    }
    Ok(host)
}

fn begin<J: Js>(js: J, hooks: &J::Value, [logger, family, operation]: [J::Value; 3]) -> JsResult<J> {
    js.call(
        &integration(js, hooks)?,
        "begin",
        &[js.string("mcp-server"), logger, family, operation],
    )
}

fn error_code<J: Js>(js: J, hooks: &J::Value, error: J::Value) -> JsResult<J> {
    js.call(&integration(js, hooks)?, "errorCode", &[js.string("mcp-server"), error])
}

fn child<J: Js>(js: J, hooks: &J::Value, logger: J::Value, scope: &str) -> JsResult<J> {
    js.call(&integration(js, hooks)?, "child", &[logger, js.string(scope)])
}

fn copy_state<J: Js>(js: J, states: &J::Value, source: J::Value, target: J::Value) -> JsResult<J> {
    let state = js.call(states, "get", &[source])?;
    if !js.is_undefined(&state) {
        js.call(states, "set", &[target, state])?;
    }
    Ok(js.undefined())
}

fn server_factory<J: Js>(js: J, hooks: &J::Value, value: J::Value) -> JsResult<J> {
    let kind = js.type_of(&value);
    if (kind != Type::Object || js.nullish(&value)) && kind != Type::Function {
        return Ok(js.undefined());
    }
    let key = js.get(hooks, "MCP_WEB_SERVER_FACTORY")?;
    let descriptor = js.call(&js.global_value("Object")?, "getOwnPropertyDescriptor", &[value, key])?;
    if js.is_undefined(&descriptor) || !js.has(&descriptor, "value")? {
        return Ok(js.undefined());
    }
    let factory = js.get(&descriptor, "value")?;
    Ok(if js.type_of(&factory) == Type::Function {
        factory
    } else {
        js.undefined()
    })
}

/// Reuses a schema's validator while its source lives, refreshing after caller edits.
fn input_schema<J: Js>(js: J, hooks: &J::Value, schema: J::Value, owner: J::Value) -> JsResult<J> {
    let owner = if js.is_undefined(&owner) { schema.clone() } else { owner };
    let cache = js.get(hooks, "SCHEMAS")?;
    // Read getters once. Key the validator by the exact detached schema it
    // consumes, even if the caller's prototype overrides JSON serialization.
    let copy = js.invoke(&js.global_value("structuredClone")?, &js.undefined(), &[schema])?;
    let serialized = js.call(&js.global_value("JSON")?, "stringify", std::slice::from_ref(&copy))?;
    let previous = js.call(&cache, "get", std::slice::from_ref(&owner))?;
    if !js.nullish(&previous) && js.equal(&js.get(&previous, "serialized")?, &serialized) {
        return js.get(&previous, "value");
    }
    let validator = js.construct(&js.get(hooks, "DefaultJsonSchemaValidator")?, &[])?;
    let value = js.invoke(&js.get(hooks, "fromJsonSchema")?, &js.undefined(), &[copy, validator])?;
    let entry = js.record(&[("serialized", serialized), ("value", value.clone())])?;
    js.call(&cache, "set", &[owner, entry])?;
    Ok(value)
}

fn hook<J: Js>(js: J, hooks: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(hooks, name)?, &js.undefined(), args)
}

/// One MCP server instance for a connection or HTTP request.
fn create_server<J: Js>(js: J, hooks: &J::Value, options: J::Value, request: J::Value) -> JsResult<J> {
    let request = if js.is_undefined(&request) {
        js.record(&[("era", js.string("modern"))])?
    } else {
        request
    };
    hook(js, hooks, "requireMcpServerBridge", &[])?;
    let limits = hook(js, hooks, "resolveLimits", std::slice::from_ref(&options))?;
    hook(
        js,
        hooks,
        "assertIdentity",
        &[js.get(&options, "name")?, js.string("server name")],
    )?;
    let version = js.call(&js.get(&options, "version")?, "trim", &[])?;
    if js.numeric(&js.get(&version, "length")?).unwrap_or_default() == 0.0 {
        return Err(js.error("TypeError", "MCP server version must not be empty"));
    }
    let server = new_server(js, hooks, &options)?;
    let names = js.new_instance("Set", &[])?;
    let catalog = js.get(&options, "tools")?;
    let snapshot = js.opt_get(&catalog, "experimentalForRequest")?;
    let info = js.get(&request, "requestInfo")?;
    let register = |options: J::Value| -> JsResult<J> {
        let context = js.record(&[
            ("server", server.clone()),
            ("names", names.clone()),
            ("options", options),
            ("request", request.clone()),
        ])?;
        hook(js, hooks, "registerExports", &[context, limits.clone()])
    };
    if !js.truthy(&info) || !js.truthy(&snapshot) {
        register(options)?;
        return Ok(server);
    }
    let scope = js.new_instance("AbortController", &[])?;
    let signals = js.array(&[js.get(&scope, "signal")?, js.get(&info, "signal")?])?;
    let signal = js.call(&js.global_value("AbortSignal")?, "any", &[signals])?;
    scope_close(js, &server, &scope)?;
    let scoped = js.object()?;
    js.spread(&scoped, options.clone())?;
    let registered = js.call(&snapshot, "call", &[catalog, signal]).and_then(|tools| {
        js.set(&scoped, "tools", &tools)?;
        hook(js, hooks, "copyPreferredState", &[options, scoped.clone()])?;
        register(scoped)
    });
    if let Err(error) = registered {
        js.call(&scope, "abort", &[])?;
        return Err(error);
    }
    Ok(server)
}

fn new_server<J: Js>(js: J, hooks: &J::Value, options: &J::Value) -> JsResult<J> {
    let identity = js.record(&[
        ("name", js.get(options, "name")?),
        ("version", js.get(options, "version")?),
    ])?;
    let tools = js.record(&[("listChanged", js.boolean(false))])?;
    let settings = js.record(&[("capabilities", js.record(&[("tools", tools)])?)])?;
    let instructions = js.get(options, "instructions")?;
    if !js.is_undefined(&instructions) {
        js.define(&settings, "instructions", &instructions)?;
    }
    js.construct(&js.get(hooks, "McpServer")?, &[identity, settings])
}

/// Aborts the request scope when the server closes; the HTTP handler also closes rejected
/// exchanges before a transport exists.
fn scope_close<J: Js>(js: J, server: &J::Value, scope: &J::Value) -> JsResult<J, ()> {
    let close = js.call(&js.get(server, "close")?, "bind", std::slice::from_ref(server))?;
    let state = js.record(&[("scope", scope.clone()), ("close", close)])?;
    let closing = bind_callback(js, &state, move |[state, _, _]| {
        js.call(&js.get(&state, "scope")?, "abort", &[])?;
        js.invoke(&js.get(&state, "close")?, &js.undefined(), &[])
    })?;
    js.set(server, "close", &closing)?;
    let inner = js.get(server, "server")?;
    let state = js.record(&[("scope", scope.clone()), ("onclose", js.get(&inner, "onclose")?)])?;
    let onclose = bind_callback(js, &state, move |[state, _, _]| {
        js.call(&js.get(&state, "scope")?, "abort", &[])?;
        let previous = js.get(&state, "onclose")?;
        if !js.nullish(&previous) {
            js.invoke(&previous, &js.undefined(), &[])?;
        }
        Ok(js.undefined())
    })?;
    js.set(&inner, "onclose", &onclose)
}

fn with_request_logger<J: Js>(js: J, hooks: &J::Value, options: J::Value) -> JsResult<J> {
    let logger = child(js, hooks, js.get(&options, "logger")?, "mcp-server-request")?;
    if js.is_undefined(&logger) {
        return Ok(options);
    }
    let copy = js.object()?;
    js.spread(&copy, options.clone())?;
    js.set(&copy, "logger", &logger)?;
    hook(js, hooks, "copyPreferredState", &[options, copy.clone()])?;
    Ok(copy)
}

/// The request operation and its first attempt: `[operation, attempt]`.
fn request_operation<J: Js>(js: J, hooks: &J::Value, options: &J::Value) -> JsResult<J, [J::Value; 2]> {
    let logger = child(js, hooks, js.get(options, "logger")?, "mcp-server-request")?;
    let family = hook(js, hooks, "serverFamily", std::slice::from_ref(options))?;
    let operation = begin(js, hooks, [logger, family, js.string("request")])?;
    let attempt = js.call(&operation, "attempt", &[js.number(1.0)])?;
    Ok([operation, attempt])
}

/// Records a 5xx response or a thrown fetch as a failed request.
fn settle_request<J: Js>(
    js: J,
    hooks: &J::Value,
    [operation, attempt]: &[J::Value; 2],
    outcome: JsResult<J>,
) -> JsResult<J> {
    let fail = |code: J::Value| -> JsResult<J, ()> {
        js.call(attempt, "fail", std::slice::from_ref(&code))?;
        js.call(operation, "fail", &[code])?;
        Ok(())
    };
    match outcome {
        Ok(response) => {
            let status = js.numeric(&js.get(&response, "status")?).unwrap_or_default();
            if status >= 500.0 {
                fail(js.string(&format!("HTTP_{status}")))?;
            } else {
                js.call(attempt, "success", &[])?;
                js.call(operation, "success", &[])?;
            }
            Ok(response)
        }
        Err(thrown) => {
            let error = js.caught(thrown)?;
            fail(error_code(js, hooks, error.clone())?)?;
            Err(js.throw(error))
        }
    }
}

/// A fetch-shaped API for hosts that accept Request/Response.
fn create_handler<J: Js>(js: J, hooks: J::Value, options: J::Value, handler_options: J::Value) -> JsResult<J> {
    let state = js.record(&[("hooks", hooks.clone()), ("options", options)])?;
    let factory = bind_callback(js, &state, move |[state, request, _]| {
        let hooks = js.get(&state, "hooks")?;
        let options = with_request_logger(js, &hooks, js.get(&state, "options")?)?;
        create_server(js, &hooks, options, request)
    })?;
    let handler = hook(js, &hooks, "createMcpHandler", &[factory, handler_options])?;
    js.set(&state, "handler", &handler)?;
    let fetch = callback_with(js, &state, |js, state, args| {
        let arg = |index: usize| args.get(index).cloned().unwrap_or_else(|| js.undefined());
        let (request, options) = (arg(0), arg(1));
        promise(js, move |scope| async move {
            let hooks = js.get(&state, "hooks")?;
            let handles = request_operation(js, &hooks, &js.get(&state, "options")?)?;
            let fetched = js.call(&js.get(&state, "handler")?, "fetch", &[request, options]);
            let outcome = scope.wait_result(fetched).await;
            settle_request(js, &hooks, &handles, outcome)
        })
    })?;
    js.record(&[
        ("fetch", fetch),
        ("close", js.get(&handler, "close")?),
        ("notify", js.get(&handler, "notify")?),
        ("bus", js.get(&handler, "bus")?),
    ])
}
