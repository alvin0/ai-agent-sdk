//! Bridge functions that JavaScript calls.
use super::{JsValue, Web, wasm_bindgen};
#[cfg(feature = "sdk-runtime")]
use ai_agent_sdk_core::js_glue::{agent_bridge, core_glue, provider_bridge, run_owned_task, run_task, sdk_bridge};

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = runJsRustTask, unchecked_return_type = "Promise<unknown>")]
pub fn run_js_rust_task(args: JsValue) -> Result<JsValue, JsValue> {
    run_task(Web, args.into()).map(super::Value::raw)
}

#[cfg(feature = "sdk-runtime")]
pub(crate) fn run_owned_rust_task(
    args: JsValue,
    task: ai_agent_sdk_core::io::bridge::BridgeTask,
) -> Result<JsValue, JsValue> {
    run_owned_task(Web, args.into(), task).map(super::Value::raw)
}

#[cfg(feature = "sdk-runtime")]
pub(crate) fn iterate_owned_rust_task(
    args: JsValue,
    task: ai_agent_sdk_core::io::bridge::BridgeTask,
) -> Result<JsValue, JsValue> {
    ai_agent_sdk_core::js_glue::iterate_owned_task(Web, &args.into(), task).map(super::Value::raw)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = providerHttpJsBridge)]
pub fn provider_http_js_bridge(method: &str, args: JsValue, hooks: JsValue) -> Result<JsValue, JsValue> {
    provider_bridge(Web, method, args.into(), hooks.into()).map(super::Value::raw)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = agentJsBridge)]
pub fn agent_js_bridge(method: &str, args: JsValue, hooks: JsValue) -> Result<JsValue, JsValue> {
    agent_bridge(Web, method, args.into(), hooks.into()).map(super::Value::raw)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = coreJsGlue)]
pub fn core_js_glue(method: &str, args: JsValue) -> Result<JsValue, JsValue> {
    core_glue(Web, method, args.into()).map(super::Value::raw)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = sdkJsGlue)]
pub fn sdk_js_glue(method: &str, args: JsValue, hooks: JsValue) -> Result<JsValue, JsValue> {
    sdk_bridge(Web, method, args.into(), hooks.into()).map(super::Value::raw)
}

#[cfg(feature = "companion-mcp")]
#[wasm_bindgen(js_name = mcpJsBridge)]
pub fn mcp_js_bridge(method: &str, args: JsValue, hooks: JsValue) -> Result<JsValue, JsValue> {
    ai_agent_sdk_core::js_glue::mcp_bridge(Web, method, args.into(), hooks.into()).map(super::Value::raw)
}

#[cfg(feature = "companion-a2a")]
#[wasm_bindgen(js_name = a2aExecutorJs)]
pub fn a2a_executor_js(method: &str, args: JsValue, hooks: JsValue) -> Result<JsValue, JsValue> {
    ai_agent_sdk_core::js_glue::a2a_executor_bridge(Web, method, args.into(), hooks.into()).map(super::Value::raw)
}

#[cfg(feature = "companion-a2a")]
#[wasm_bindgen(js_name = a2aLinkJs)]
pub fn a2a_link_js(method: &str, args: JsValue, hooks: JsValue) -> Result<JsValue, JsValue> {
    ai_agent_sdk_core::js_glue::a2a_link_bridge(Web, method, args.into(), hooks.into()).map(super::Value::raw)
}

#[cfg(feature = "companion-sandbox")]
#[wasm_bindgen(js_name = sandboxJsBridge)]
pub fn sandbox_js_bridge(method: &str, args: JsValue, hooks: JsValue) -> Result<JsValue, JsValue> {
    ai_agent_sdk_core::js_glue::sandbox_bridge(Web, method, args.into(), hooks.into()).map(super::Value::raw)
}
