use ai_agent_sdk_core::model_limits;
use napi_derive::napi;

#[napi]
pub fn model_default_output(requested: f64, output_ceiling: f64, context_window: f64) -> f64 {
    model_limits::default_output(requested, output_ceiling, context_window)
}

#[napi]
pub fn model_token_limit_exceeded(requested: f64, limit: f64, reserve_input: bool) -> bool {
    model_limits::token_limit_exceeded(requested, limit, reserve_input)
}
