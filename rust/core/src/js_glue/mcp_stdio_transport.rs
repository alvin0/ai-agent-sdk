use super::{
    Js, JsResult, Type,
    callback::{bind_callback, call_sync, call_value},
    promise::{Deferred, Scope, promise},
    sync_policy,
};
use crate::node::mcp_server;
use serde_json::{Value, json};

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let operation = js.get(&args, "0")?;
    let state = js.get(&args, "1")?;
    let input = js.get(&args, "2")?;
    let options = js.get(&args, "3")?;
    match js.text(&operation).as_deref() {
        Some("init") => install(js, state, (input, options), hooks),
        Some("activeRequests") => js.get(&js.get(&state, "pending")?, "size"),
        Some("sessionId") => js.get(&js.get(&state, "inner")?, "sessionId"),
        Some("setSessionId") => {
            js.set(&js.get(&state, "inner")?, "sessionId", &input)?;
            Ok(js.undefined())
        }
        Some("setProtocolVersion") => inner(js, &state, ("setProtocolVersion", true), &[input]),
        Some("setSupportedProtocolVersions") => inner(js, &state, ("setSupportedProtocolVersions", true), &[input]),
        Some("start") => inner(js, &state, ("start", false), &[]),
        Some("send") => promise(
            js,
            |scope| async move { send(js, &scope, &state, (input, options)).await },
        ),
        Some("close") => promise(js, |scope| async move {
            transition(js, &state, "abort", json!({}))?;
            call_value(js, &scope, "mcpServer.closeTransport", || {
                js.call(&js.get(&state, "inner")?, "close", &[])
            })
            .await?;
            Ok(js.undefined())
        }),
        Some("whenIdle") => idle(js, &state),
        _ => Err(js.error("TypeError", "Unknown MCP stdio transport operation")),
    }
}

fn install<J: Js>(js: J, owner: J::Value, (inner, logger): (J::Value, J::Value), hooks: J::Value) -> JsResult<J> {
    let state = js.record(&[
        ("inner", inner.clone()),
        ("owner", owner),
        ("logger", logger),
        ("hooks", hooks),
        ("pending", js.new_instance("Map", &[])?),
        ("idleWaiters", js.new_instance("Set", &[])?),
        ("keys", js.array(&[])?),
    ])?;
    let close = bind_callback(js, &state, move |[state, _, _]| {
        transition(js, &state, "abort", json!({}))?;
        forward(js, &state, "onclose", &[])?;
        Ok(js.undefined())
    })?;
    let error = bind_callback(js, &state, move |[state, error, _]| {
        forward(js, &state, "onerror", &[error])
    })?;
    let receive = bind_callback(js, &state, move |[state, message, extra]| {
        receive(js, &state, message, extra)
    })?;
    js.set(&inner, "onclose", &close)?;
    js.set(&inner, "onerror", &error)?;
    js.set(&inner, "onmessage", &receive)?;
    Ok(state)
}

fn forward<J: Js>(js: J, state: &J::Value, method: &'static str, args: &[J::Value]) -> JsResult<J> {
    call_sync(js, method, || js.opt_call(&js.get(state, "owner")?, method, args))
}

fn inner<J: Js>(js: J, state: &J::Value, (method, optional): (&'static str, bool), args: &[J::Value]) -> JsResult<J> {
    call_sync(js, method, || {
        let inner = js.get(state, "inner")?;
        if optional {
            js.opt_call(&inner, method, args)
        } else {
            js.call(&inner, method, args)
        }
    })
}

fn idle<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    if js.numeric(&js.get(&js.get(state, "pending")?, "size")?) == Some(0.0) {
        return js.call(&js.global_value("Promise")?, "resolve", &[]);
    }
    let deferred = Deferred::new(js)?;
    js.call(&js.get(state, "idleWaiters")?, "add", &[deferred.resolve])?;
    Ok(deferred.promise)
}

fn key<J: Js>(js: J, message: &J::Value, request: bool) -> JsResult<J, Option<Value>> {
    let id = js.get(message, "id")?;
    let has_field = if request {
        js.type_of(&js.get(message, "method")?) == Type::String
    } else {
        js.has(message, "result")? || js.has(message, "error")?
    };
    let facts = js.record(&[("id", id), ("hasField", js.boolean(has_field))])?;
    let facts = sync_policy::encode(js, facts)?;
    let result = mcp_server::policy("messageKey", &facts).map_err(|error| {
        js.error(
            "Error",
            error.get("message").and_then(Value::as_str).unwrap_or_default(),
        )
    })?;
    Ok((!result.is_null()).then_some(result))
}

fn receive<J: Js>(js: J, state: &J::Value, message: J::Value, extra: J::Value) -> JsResult<J> {
    let key = key(js, &message, true)?;
    transition(js, state, "receive", json!({ "key": key.as_ref() }))?;
    if let Err(error) = forward(js, state, "onmessage", &[message, extra]) {
        finish(js, state, key.as_ref(), ("error", Some("MCP_REQUEST_DISPATCH_FAILED")))?;
        return Err(error);
    }
    Ok(js.undefined())
}

async fn send<J: Js>(
    js: J,
    scope: &Scope<J>,
    state: &J::Value,
    (message, options): (J::Value, J::Value),
) -> JsResult<J> {
    let key = key(js, &message, false)?;
    let result = async {
        call_value(js, scope, "mcpServer.sendTransport", || {
            js.call(&js.get(state, "inner")?, "send", &[message.clone(), options])
        })
        .await?;
        if key.is_some() {
            let status = if js.has(&message, "error")? { "error" } else { "success" };
            finish(js, state, key.as_ref(), (status, None))?;
        }
        Ok(js.undefined())
    }
    .await;
    if result.is_err() {
        finish(js, state, key.as_ref(), ("error", Some("MCP_STDIO_SEND_FAILED")))?;
    }
    result
}

fn finish<J: Js>(
    js: J,
    state: &J::Value,
    key: Option<&Value>,
    (status, code): (&str, Option<&str>),
) -> JsResult<J, ()> {
    if let Some(key) = key {
        let mut facts = json!({ "key": key, "status": status });
        if let (Some(fields), Some(code)) = (facts.as_object_mut(), code) {
            fields.insert("code".to_owned(), json!(code));
        }
        transition(js, state, "finish", facts)?;
    }
    Ok(())
}

fn transition<J: Js>(js: J, state: &J::Value, operation: &str, facts: Value) -> JsResult<J, ()> {
    let mut input = facts.as_object().cloned().unwrap_or_default();
    input.insert("operation".to_owned(), json!(operation));
    input.insert("pending".to_owned(), sync_policy::encode(js, js.get(state, "keys")?)?);
    let result = mcp_server::policy("step", &Value::Object(input)).map_err(|error| {
        js.error(
            "Error",
            error.get("message").and_then(Value::as_str).unwrap_or_default(),
        )
    })?;
    js.set(state, "keys", &decode_field(js, &result, "pending")?)?;
    let pending = js.get(state, "pending")?;
    for action in result.get("actions").and_then(Value::as_array).into_iter().flatten() {
        apply(js, state, &pending, action)?;
    }
    if result.get("notifyIdle").and_then(Value::as_bool) == Some(true) {
        let waiters = js.get(state, "idleWaiters")?;
        let (settle, _owner) = js.scoped_function(move |[resolve, _, _]| js.invoke(&resolve, &js.undefined(), &[]))?;
        js.call(&waiters, "forEach", &[settle])?;
        js.call(&waiters, "clear", &[])?;
    }
    Ok(())
}

fn apply<J: Js>(js: J, state: &J::Value, pending: &J::Value, action: &Value) -> JsResult<J, ()> {
    let key = decode_field(js, action, "key")?;
    let status = action.get("status").and_then(Value::as_str).unwrap_or_default();
    if status == "start" {
        let hooks = js.get(state, "hooks")?;
        let logger = js.call(
            &hooks,
            "safeChildLogger",
            &[js.get(state, "logger")?, js.string("mcp-server-request")],
        )?;
        let operation = js.call(&hooks, "beginStdioServerOperation", &[logger, js.string("request")])?;
        let attempt = js.call(&operation, "attempt", &[js.number(1.0)])?;
        js.call(
            pending,
            "set",
            &[key, js.record(&[("operation", operation), ("attempt", attempt)])?],
        )?;
        return Ok(());
    }
    let row = js.call(pending, "get", std::slice::from_ref(&key))?;
    if status != "aborted" {
        js.call(pending, "delete", &[key])?;
    }
    let method = match status {
        "success" => "success",
        "error" => "fail",
        _ => "abort",
    };
    if !js.is_undefined(&row) {
        let code = decode_field(js, action, "code")?;
        for field in ["attempt", "operation"] {
            js.call(&js.get(&row, field)?, method, std::slice::from_ref(&code))?;
        }
    }
    Ok(())
}

fn decode_field<J: Js>(js: J, value: &Value, key: &str) -> JsResult<J> {
    match value.get(key) {
        Some(value) => sync_policy::decode(js, value.clone()),
        None => Ok(js.undefined()),
    }
}
