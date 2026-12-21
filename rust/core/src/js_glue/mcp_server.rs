mod calls;
mod capture;
mod request;
mod response;
mod surface;
mod surface_register;

use super::{
    Js, JsResult,
    callback::callback_with,
    promise::{Scope, promise},
};

pub(super) fn preferred<J: Js>(js: J, input: J::Value, hooks: J::Value) -> JsResult<J> {
    let operation = js.text(&js.get(&input, "0")?).unwrap_or_default();
    let args = js.get(&input, "1")?;
    if operation == "surface" {
        return surface::dispatch(js, &args, hooks);
    }
    if operation != "mcpPreferredServer" {
        return calls::dispatch(js, &operation, &args, hooks);
    }
    create(js, js.get(&args, "0")?, hooks)
}

fn create<J: Js>(js: J, definition: J::Value, hooks: J::Value) -> JsResult<J> {
    let state = capture::definition(js, &definition, hooks)?;
    let factory = callback_with(js, &state, |js, state, args| {
        let options = options(js, &state, arg(js, args, 1))?;
        let hooks = js.get(&state, "hooks")?;
        js.call(&hooks, "createSdkMcpServer", &[options, arg(js, args, 0)])
    })?;
    let handle = callback_with(js, &state, |js, state, args| {
        let input = arg(js, args, 0);
        let options = arg(js, args, 1);
        promise(js, |scope| handle_request(js, scope, state, (input, options)))
    })?;
    let server = js.record(&[("handle", handle)])?;
    let symbol = js.get(&js.get(&state, "hooks")?, "MCP_WEB_SERVER_FACTORY")?;
    let descriptor = js.record(&[("value", factory), ("enumerable", js.boolean(false))])?;
    js.call(
        &js.global_value("Object")?,
        "defineProperty",
        &[server.clone(), symbol, descriptor],
    )?;
    freeze(js, server)
}

async fn handle_request<J: Js>(
    js: J,
    scope: Scope<J>,
    state: J::Value,
    (input, invocation): (J::Value, J::Value),
) -> JsResult<J> {
    if !js.is_instance(&input, &js.global_value("Request")?)? {
        return Err(js.error("TypeError", "MCP Web server requires a Request"));
    }
    let extra = js.opt_get(&invocation, "signal")?;
    let signal = if js.is_undefined(&extra) {
        js.get(&input, "signal")?
    } else {
        let signals = js.array(&[js.get(&input, "signal")?, js.get(&invocation, "signal")?])?;
        js.call(&js.global_value("AbortSignal")?, "any", &[signals])?
    };
    js.call(&signal, "throwIfAborted", &[])?;
    let limit = js.numeric(&js.get(&state, "maxInputBytes")?).unwrap_or_default();
    let Some(input) = request::bounded(js, &scope, (&input, &signal), limit).await? else {
        return http_failure(js, false);
    };
    let options = options(js, &state, js.string("mcp-web-server"))?;
    let hooks = js.get(&state, "hooks")?;
    let handler = js.call(&hooks, "createSdkMcpHandler", &[options])?;
    let reply = scope.wait_result(js.call(&handler, "fetch", &[input])).await;
    match reply
        .and_then(|reply| response::bounded(js, reply, js.get(&state, "maxOutputBytes")?, js.get(&handler, "close")?))
    {
        Ok(reply) => Ok(reply),
        Err(error) => {
            response::settle_close(js, &scope, &js.get(&handler, "close")?).await;
            Err(error)
        }
    }
}

fn options<J: Js>(js: J, state: &J::Value, family: J::Value) -> JsResult<J> {
    let base = js.get(state, "options")?;
    let options = js.object()?;
    js.spread(&options, base.clone())?;
    js.set(&options, "integrationFamily", &family)?;
    js.call(&js.get(state, "hooks")?, "copyPreferredState", &[base, options.clone()])?;
    Ok(options)
}

fn http_failure<J: Js>(js: J, output: bool) -> JsResult<J> {
    let value = crate::mcp::server_http_failure(&serde_json::json!({ "response": output }));
    let status = if output { 500.0 } else { 413.0 };
    js.call(
        &js.global_value("Response")?,
        "json",
        &[
            js.parse(js.string(&value.to_string()))?,
            js.record(&[("status", js.number(status))])?,
        ],
    )
}

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "freeze", &[value])
}

fn arg<J: Js>(js: J, args: &[J::Value], index: usize) -> J::Value {
    args.get(index).cloned().unwrap_or_else(|| js.undefined())
}
