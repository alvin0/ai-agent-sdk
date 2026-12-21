use super::Node;
use ai_agent_sdk_core::js_glue::{agent_bridge, core_glue, provider_bridge, run_task, sdk_bridge};
use napi::{Env, bindgen_prelude::Unknown};
use napi_derive::napi;

#[napi(js_name = "runJsRustTask")]
pub fn run_js_rust_task(env: Env, args: Unknown<'_>) -> napi::Result<Unknown<'static>> {
    let (js, frame) = Node::enter(env.raw());
    js.return_to_js(frame, js.root(args).and_then(|args| run_task(js, args)))
}

#[napi(js_name = "providerHttpJsBridge")]
pub fn provider_http_js_bridge(
    env: Env,
    method: String,
    args: Unknown<'_>,
    hooks: Unknown<'_>,
) -> napi::Result<Unknown<'static>> {
    let (js, frame) = Node::enter(env.raw());
    let run = || provider_bridge(js, &method, js.root(args)?, js.root(hooks)?);
    js.return_to_js(frame, run())
}

#[napi(js_name = "agentJsBridge")]
pub fn agent_js_bridge(
    env: Env,
    method: String,
    args: Unknown<'_>,
    hooks: Unknown<'_>,
) -> napi::Result<Unknown<'static>> {
    let (js, frame) = Node::enter(env.raw());
    let run = || agent_bridge(js, &method, js.root(args)?, js.root(hooks)?);
    js.return_to_js(frame, run())
}

#[napi(js_name = "coreJsGlue")]
pub fn core_js_glue(env: Env, method: String, args: Unknown<'_>) -> napi::Result<Unknown<'static>> {
    let (js, frame) = Node::enter(env.raw());
    js.return_to_js(frame, js.root(args).and_then(|args| core_glue(js, &method, args)))
}

#[napi(js_name = "sdkJsGlue")]
pub fn sdk_js_glue(env: Env, method: String, args: Unknown<'_>, hooks: Unknown<'_>) -> napi::Result<Unknown<'static>> {
    let (js, frame) = Node::enter(env.raw());
    let run = || sdk_bridge(js, &method, js.root(args)?, js.root(hooks)?);
    js.return_to_js(frame, run())
}
