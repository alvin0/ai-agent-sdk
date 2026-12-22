use super::{
    Js, JsResult,
    callback::{bind_callback, call_sync, call_value},
    iterable,
    promise::promise,
};
use crate::node::mcp_client;
use std::slice::from_ref;

const TRANSPORT_FIELDS: &[&str] = &["command", "args", "env", "stderr", "cwd", "maxBufferSize"];

pub(super) fn create<J: Js>(js: J, options: J::Value, hooks: J::Value) -> JsResult<J> {
    let transport = js.object()?;
    for &key in TRANSPORT_FIELDS {
        js.set(&transport, key, &js.get(&options, key)?)?;
    }
    let lifecycle = js.object()?;
    js.copy_except(&lifecycle, &options, TRANSPORT_FIELDS)?;
    let command = js.get(&transport, "command")?;
    if let Some(text) = js.text(&command) {
        mcp_client::validate_command(&text).map_err(|error| {
            js.error(
                "TypeError",
                error
                    .get("message")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default(),
            )
        })?;
    } else {
        // Keep platform errors and any thrown values from user-defined String wrappers.
        let trimmed = js.call(&command, "trim", &[])?;
        if js.numeric(&js.get(&trimmed, "length")?) == Some(0.0) {
            return Err(js.error("TypeError", "MCP stdio command must not be empty"));
        }
    }
    let state = js.record(&[("transport", transport), ("hooks", hooks.clone())])?;
    let factory = bind_callback(js, &state, move |[state, _, _]| build_transport(js, &state))?;
    let runtime = js.record(&[("integrationFamily", js.string("mcp-stdio-client"))])?;
    js.construct(&js.get(&hooks, "McpClientConnection")?, &[lifecycle, factory, runtime])
}

fn build_transport<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    call_sync(js, "mcpClient.stdioTransport", || {
        let captured = js.get(state, "transport")?;
        let options = js.record(&[("command", js.get(&captured, "command")?)])?;
        for &key in TRANSPORT_FIELDS.iter().skip(1) {
            let value = js.get(&captured, key)?;
            if js.is_undefined(&value) {
                continue;
            }
            let field = match key {
                "args" => iterable::collect(js, &value)?,
                "env" => {
                    let result = js.object()?;
                    js.spread(&result, value)?;
                    result
                }
                _ => value,
            };
            js.define(&options, key, &field)?;
        }
        let ctor = js.get(&js.get(state, "hooks")?, "StdioClientTransport")?;
        js.construct(&ctor, from_ref(&options))
    })
}

pub(super) fn connect<J: Js>(js: J, options: J::Value, hooks: J::Value) -> JsResult<J> {
    promise(js, |scope| async move {
        let connection = create(js, options, hooks.clone())?;
        let result = call_value(js, &scope, "mcpClient.connect", || js.call(&connection, "connect", &[])).await;
        let Err(error) = result else {
            return Ok(connection);
        };
        let cause = js.caught(error)?;
        let cleanup = call_value(js, &scope, "mcpClient.closeWithReport", || {
            js.call(&connection, "closeWithReport", &[])
        })
        .await?;
        let status = js.get(&js.get(&connection, "state")?, "status")?;
        let (stage, evidence) = mcp_client::startup_failure(js.text(&status).as_deref());
        let evidence = js.parse(js.string(&evidence.to_string()))?;
        Err(js.throw(js.construct(
            &js.get(&hooks, "McpConnectionError")?,
            &[js.string(stage), evidence, cleanup, cause],
        )?))
    })
}
