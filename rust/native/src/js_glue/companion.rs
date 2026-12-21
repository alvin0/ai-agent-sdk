use super::Node;
use napi::{Env, bindgen_prelude::Unknown};
use napi_derive::napi;

#[cfg(feature = "companion-mcp")]
#[napi(js_name = "mcpJsBridge")]
pub fn mcp_js_bridge(
    env: Env,
    method: String,
    args: Unknown<'_>,
    hooks: Unknown<'_>,
) -> napi::Result<Unknown<'static>> {
    let (js, frame) = Node::enter(env.raw());
    let result = (|| ai_agent_sdk_core::js_glue::mcp_bridge(js, &method, js.root(args)?, js.root(hooks)?))();
    js.return_to_js(frame, result)
}

#[cfg(feature = "companion-a2a")]
#[napi(js_name = "a2aExecutorJs")]
pub fn a2a_executor_js(
    env: Env,
    method: String,
    args: Unknown<'_>,
    hooks: Unknown<'_>,
) -> napi::Result<Unknown<'static>> {
    let (js, frame) = Node::enter(env.raw());
    let result = (|| ai_agent_sdk_core::js_glue::a2a_executor_bridge(js, &method, js.root(args)?, js.root(hooks)?))();
    js.return_to_js(frame, result)
}

#[cfg(feature = "companion-a2a")]
#[napi(js_name = "a2aLinkJs")]
pub fn a2a_link_js(env: Env, method: String, args: Unknown<'_>, hooks: Unknown<'_>) -> napi::Result<Unknown<'static>> {
    let (js, frame) = Node::enter(env.raw());
    let result = (|| ai_agent_sdk_core::js_glue::a2a_link_bridge(js, &method, js.root(args)?, js.root(hooks)?))();
    js.return_to_js(frame, result)
}

#[cfg(feature = "companion-sandbox")]
#[napi(js_name = "sandboxJsBridge")]
pub fn sandbox_js_bridge(
    env: Env,
    method: String,
    args: Unknown<'_>,
    hooks: Unknown<'_>,
) -> napi::Result<Unknown<'static>> {
    let (js, frame) = Node::enter(env.raw());
    let result = (|| ai_agent_sdk_core::js_glue::sandbox_bridge(js, &method, js.root(args)?, js.root(hooks)?))();
    js.return_to_js(frame, result)
}
