use super::{Js, JsResult, Scope, Startup, bind_callback, from_ref, invoke, text};

pub(super) fn create<J: Js>(js: J, host: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let options = js.get(host, "options")?;
    let identity = js.record(&[
        (
            "name",
            default(js, js.get(&options, "clientName")?, crate::mcp::client::CLIENT),
        ),
        (
            "version",
            default(js, js.get(&options, "clientVersion")?, crate::mcp::client::VERSION),
        ),
    ])?;
    let state = js.record(&[("host", host.clone()), ("hooks", hooks.clone())])?;
    let changed = bind_callback(js, &state, move |[state, error, items]| {
        on_changed(js, &state, error, items)
    })?;
    let mode = default(js, js.get(&options, "protocol")?, "auto");
    let tools = js.record(&[("autoRefresh", js.boolean(true)), ("onChanged", changed)])?;
    let options = js.record(&[
        ("capabilities", js.object()?),
        ("versionNegotiation", js.record(&[("mode", mode)])?),
        ("listChanged", js.record(&[("tools", tools)])?),
    ])?;
    let generation = js.construct(&js.get(hooks, "Client")?, &[identity, options])?;
    js.set(&state, "generation", &generation)?;
    Ok(generation)
}

fn default<J: Js>(js: J, value: J::Value, fallback: &str) -> J::Value {
    if js.nullish(&value) { js.string(fallback) } else { value }
}

fn on_changed<J: Js>(js: J, state: &J::Value, error: J::Value, items: J::Value) -> JsResult<J> {
    let host = js.get(state, "host")?;
    let generation = js.get(state, "generation")?;
    if !js.truthy(&js.call(&host, "acceptsGeneration", from_ref(&generation))?) {
        return Ok(js.undefined());
    }
    let hooks = js.get(state, "hooks")?;
    if !js.equal(&error, &js.null()) || js.equal(&items, &js.null()) {
        if let Err(error) = notify(js, (&host, &hooks), &error, false) {
            js.caught(error)?;
        }
    } else {
        let pending = invoke(js, &hooks, "enqueueToolSync", &[host, generation, items])?;
        let observe = bind_callback(js, state, move |[state, failure, _]| {
            if let Err(error) = notify(
                js,
                (&js.get(&state, "host")?, &js.get(&state, "hooks")?),
                &failure,
                true,
            ) {
                js.caught(error)?;
            }
            Ok(js.undefined())
        })?;
        js.call(&pending, "catch", &[observe])?;
    }
    Ok(js.undefined())
}

fn notify<J: Js>(js: J, (host, hooks): (&J::Value, &J::Value), error: &J::Value, normalize: bool) -> JsResult<J> {
    let options = js.get(host, "options")?;
    let listener = js.get(&options, "onStateChange")?;
    if js.nullish(&listener) {
        return Ok(js.undefined());
    }
    let state = js.object()?;
    js.spread(&state, js.get(host, "currentState")?)?;
    if !js.equal(error, &js.null()) || normalize {
        let value = if normalize {
            invoke(js, hooks, "errorOf", from_ref(error))?
        } else {
            error.clone()
        };
        js.set(&state, "error", &value)?;
        let code = invoke(js, hooks, "integrationErrorCode", from_ref(error))?;
        js.set(
            &state,
            "supportError",
            &invoke(
                js,
                hooks,
                "mcpSupportError",
                &[code, js.string("mcp-client"), js.string("MCP client operation failed")],
            )?,
        )?;
    }
    let frozen = js.call(&js.global_value("Object")?, "freeze", &[state])?;
    js.invoke(&listener, &options, &[frozen])
}

pub(super) async fn start<J: Js>(
    job: &Startup<J>,
    scope: &Scope<J>,
    [state, generation, transport]: [&J::Value; 3],
    index: J::Value,
) -> JsResult<J, ()> {
    let js = job.js;
    let data = js.record(&[("generation", generation.clone()), ("transport", transport.clone())])?;
    let connect = bind_callback(js, &data, move |[data, _, _]| {
        js.call(&js.get(&data, "generation")?, "connect", &[js.get(&data, "transport")?])
    })?;
    let host = &job.host;
    let options = || js.get(host, "options");
    let timeout = js.get(host, "operationTimeoutMs")?;
    let message = message(
        js,
        host,
        "' exceeded ",
        &[js.get(host, "operationTimeoutMs")?, js.string("ms")],
    )?;
    scope
        .wait_result(job.call(
            "withAbortTimeout",
            &[connect, timeout, message, js.get(&options()?, "signal")?],
        ))
        .await?;
    accepted(js, host, generation, "' closed during startup")?;
    scope
        .wait_result(job.call(
            "enqueueToolSync",
            &[
                host.clone(),
                generation.clone(),
                js.undefined(),
                js.get(&options()?, "signal")?,
            ],
        ))
        .await?;
    accepted(js, host, generation, "' closed during tool discovery")?;
    let now = js.call(&js.global_value("Date")?, "now", &[])?;
    js.call(host, "markConnected", &[now])?;
    js.set(state, "starting", &js.boolean(false))?;
    let attempts = js.get(host, "reconnectAttempts")?;
    let kind = transport_kind(job, transport)?;
    let facts = job.call(
        "protocolState",
        &[
            generation.clone(),
            js.string(kind),
            js.boolean(js.numeric(&index).is_some_and(|index| index > 0.0)),
        ],
    )?;
    js.call(
        host,
        "publish",
        &[
            js.string("ready"),
            attempts,
            js.undefined(),
            js.record(&[("protocol", facts)])?,
        ],
    )?;
    Ok(())
}

fn accepted<J: Js>(js: J, host: &J::Value, generation: &J::Value, suffix: &str) -> JsResult<J, ()> {
    if !js.truthy(&js.call(host, "acceptsGeneration", from_ref(generation))?) {
        return Err(js.throw(js.new_instance("Error", &[message(js, host, suffix, &[])?])?));
    }
    Ok(())
}

fn message<J: Js>(js: J, host: &J::Value, suffix: &str, trailing: &[J::Value]) -> JsResult<J> {
    let mut fragments = vec![
        js.string("MCP connection '"),
        js.get(host, "serverName")?,
        js.string(suffix),
    ];
    fragments.extend_from_slice(trailing);
    text(js, &fragments)
}

fn transport_kind<J: Js>(job: &Startup<J>, transport: &J::Value) -> JsResult<J, &'static str> {
    let js = job.js;
    for (class, kind) in [
        ("StreamableHTTPClientTransport", "streamable-http"),
        ("SSEClientTransport", "sse"),
    ] {
        if js.is_instance(transport, &js.get(&job.hooks, class)?)? {
            return Ok(kind);
        }
    }
    Ok("custom")
}
