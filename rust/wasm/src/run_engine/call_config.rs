use super::error;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(js_name = callConfigProjection)]
pub fn call_config_projection(provider: &str, model: &str, request: &str) -> Result<u8, JsError> {
    ai_agent_sdk_core::run_engine::call_config_projection(provider, model, request).map_err(error)
}

#[wasm_bindgen(js_name = transportAttempt)]
pub fn transport_attempt(packet: &str) -> Result<String, JsError> {
    ai_agent_sdk_core::run_engine::transport_attempt(packet).map_err(error)
}
