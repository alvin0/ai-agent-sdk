use ai_agent_sdk_core::model_limits;
use napi::bindgen_prelude::{Function, Result};
use napi_derive::napi;

#[napi]
pub fn model_default_output(requested: f64, output_ceiling: f64, context_window: f64) -> f64 {
    model_limits::default_output(requested, output_ceiling, context_window)
}

#[napi]
pub fn model_token_limit_exceeded(requested: f64, limit: f64, reserve_input: bool) -> bool {
    model_limits::token_limit_exceeded(requested, limit, reserve_input)
}

#[napi(ts_args_type = "read: (fact: number) => number")]
pub fn model_input_plan(read: Function<'_, u32, u32>) -> Result<u32> {
    model_limits::model_input_plan(|fact| read.apply((), fact as u32)).map(|plan| plan as u32)
}

#[napi(ts_args_type = "read: (fact: number) => number")]
pub fn model_metadata_plan(read: Function<'_, u32, f64>) -> Result<u32> {
    model_limits::metadata::validate(|fact| read.apply((), fact as u32)).map(|issue| issue as u32)
}

#[napi(ts_args_type = "operation: number, read: (fact: number) => number")]
pub fn model_runtime_decision(operation: u32, read: Function<'_, u32, u32>) -> Result<u32> {
    ai_agent_sdk_core::runtime::policy::decide(operation, |fact| read.apply((), fact))
}

#[napi]
pub fn catalog_packet(operation: String, input: String) -> String {
    model_limits::window::packet(&operation, &input)
}

#[napi]
pub fn model_call_packet(operation: String, input: String) -> String {
    ai_agent_sdk_core::runtime::model_call_packet(&operation, &input)
}
