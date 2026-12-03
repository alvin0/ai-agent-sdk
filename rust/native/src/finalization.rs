use crate::binding_error;
use ai_agent_sdk_core::execution::finalization;
use napi::bindgen_prelude::Result;
use napi_derive::napi;

#[napi]
pub fn finalize_window_reason(kind: u8, forced: bool, work_step: f64, max_steps: f64) -> bool {
    finalization::finalize_window_reason(kind, forced, work_step, max_steps)
}

#[napi]
pub fn finalize_window_fits(spent: f64, reserve: f64, max_tokens: f64) -> bool {
    finalization::finalize_window_fits(spent, reserve, max_tokens)
}

#[napi]
pub fn finalized_answer_action(flags: f64) -> Result<u32> {
    finalization::finalized_answer_action(flags)
        .map(|action| action as u32)
        .map_err(binding_error)
}

#[napi]
pub fn terminal_answer_action(phase: u8, flags: f64, work_steps: f64, max_steps: f64) -> Result<u32> {
    finalization::terminal_answer_action(phase, flags, work_steps, max_steps)
        .map(|action| action as u32)
        .map_err(binding_error)
}

#[napi]
pub fn final_round_disposition(flags: f64) -> Result<u32> {
    finalization::final_round_disposition(flags)
        .map(|disposition| disposition as u32)
        .map_err(binding_error)
}
