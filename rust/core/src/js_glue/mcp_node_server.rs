//! `glue('mcpNodeServer', [action, inputs], hooks)`: mcp-node-server's stdio host — operation
//! evidence phases, the reported idempotent close, stdio serving and the node:http adapter. The
//! MCP SDK's transports and servers arrive through `hooks`.

mod close;
mod evidence;
mod serve;

use super::{Js, JsResult};

pub(super) fn dispatch<J: Js>(js: J, method: &str, args: J::Value, hooks: J::Value) -> JsResult<J> {
    if method == "mcpStdioTransport" {
        return super::mcp_stdio_transport::dispatch(js, args, hooks);
    }
    let action = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let inputs = js.get(&args, "1")?;
    let at = |index: &'static str| js.get_static(&inputs, index);
    match action.as_str() {
        "beginOperation" => evidence::begin(js, &hooks, at("0")?, at("1")?),
        "safeChildLogger" => Ok(evidence::child_logger(js, &at("0")?, at("1")?)),
        "reportedClose" => close::reported(js, &hooks, [at("0")?, at("1")?, at("2")?, at("3")?]),
        "serveStdio" => serve::stdio(js, &hooks, at("0")?, at("1")?),
        "serveSdkStdio" => serve::sdk_stdio(js, &hooks, at("0")?, at("1")?),
        "nodeHandler" => serve::node_handler(js, &hooks, at("0")?),
        _ => Err(js.error("TypeError", "Unknown MCP node server operation")),
    }
}

fn hook<J: Js>(js: J, hooks: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(hooks, name)?, &js.undefined(), args)
}

/// `bridge().policy(operation, input)`.
fn policy<J: Js>(js: J, hooks: &J::Value, operation: &str, input: J::Value) -> JsResult<J> {
    let bridge = hook(js, hooks, "bridge", &[])?;
    js.call(&bridge, "policy", &[js.string(operation), input])
}

fn arg<J: Js>(js: J, args: &[J::Value], index: usize) -> J::Value {
    args.get(index).cloned().unwrap_or_else(|| js.undefined())
}
