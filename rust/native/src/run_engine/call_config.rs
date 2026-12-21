use crate::binding_error;
use napi::Result;
use napi_derive::napi;

#[napi]
pub fn call_config_projection(provider: String, model: String, request: String) -> Result<u8> {
    ai_agent_sdk_core::run_engine::call_config_projection(&provider, &model, &request).map_err(binding_error)
}

#[napi]
pub fn transport_attempt(packet: String) -> Result<String> {
    ai_agent_sdk_core::run_engine::transport_attempt(&packet).map_err(binding_error)
}
