use ai_agent_sdk_core::agent_mode::answer;
use ai_agent_sdk_core::agent_mode::{self, Fact};
use napi::bindgen_prelude::{Function, Result};
use napi_derive::napi;

type FactReader<'env> = Function<'env, u32, f64>;

fn read(callback: &FactReader<'_>, fact: Fact) -> Result<f64> {
    callback.apply((), fact as u32)
}

#[napi(ts_args_type = "read: (fact: number) => number, limit: number")]
pub fn deep_mode_decision(callback: FactReader<'_>, limit: f64) -> Result<u32> {
    agent_mode::deep_mode_decision(|fact| read(&callback, fact), limit).map(|decision| decision as u32)
}

#[napi(ts_args_type = "basic: boolean, read: (fact: number) => number")]
pub fn agent_mode_completion_gate(basic: bool, callback: FactReader<'_>) -> Result<bool> {
    agent_mode::completion_eligible(basic, |fact| read(&callback, fact))
}

#[napi(ts_args_type = "read: (fact: number) => number")]
pub fn agent_mode_submission_gate(callback: FactReader<'_>) -> Result<bool> {
    agent_mode::submission_allowed(|fact| read(&callback, fact))
}

#[napi(ts_args_type = "candidate: boolean, read: (fact: number) => number")]
pub fn agent_mode_progress_gate(candidate: bool, callback: FactReader<'_>) -> Result<u32> {
    agent_mode::progress_decision(candidate, |fact| read(&callback, fact)).map(|decision| decision as u32)
}

#[napi]
pub fn agent_answer_hold(prefix: bool, leading_marker: bool) -> bool {
    answer::hold_marker_text(prefix, leading_marker)
}

#[napi(ts_args_type = "phase: number, read: (fact: number) => number")]
pub fn agent_answer_directive(phase: u32, callback: FactReader<'_>) -> Result<u32> {
    let phase = answer::AnswerPhase::try_from(phase).map_err(crate::binding_error)?;
    answer::answer_directive(phase, |fact| callback.apply((), fact as u32)).map(|directive| directive as u32)
}
