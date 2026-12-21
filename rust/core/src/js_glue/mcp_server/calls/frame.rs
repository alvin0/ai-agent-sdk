//! Synchronous ingress/egress for the prepared server dispatch effect.
use super::{Js, JsResult, error_result, support, tool::packet};
use crate::{js_json_utf16::decode_with, mcp};
use serde_json::Value;

fn result<J: Js>(js: J, response: &Value) -> JsResult<J> {
    let result = response
        .get("result")
        .ok_or_else(|| js.error("Error", "Missing MCP result"))?;
    js.parse(js.string(&decode_with(result.to_string(), false)))
}

pub(super) fn missing<J: Js>(js: J, name: J::Value) -> JsResult<J> {
    let name = packet(js, name)?;
    result(js, &mcp::unknown_tool(&name))
}

pub(super) fn failed<J: Js>(js: J, options: J::Value, args: &J::Value) -> JsResult<J> {
    let message = support::error_message(js, &options, js.get(args, "1")?, "tool operation failed")?;
    error_result(js, message, "TOOL_OPERATION_FAILED")
}
