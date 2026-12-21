use crate::typed_array::prepare_typed_array;
use ai_agent_sdk_core::agent_mode::{self, Fact, answer, definition};
use napi::Env;
use napi::bindgen_prelude::{FnArgs, Function, Result, Uint16Array, Uint16ArraySlice, Utf16String};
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

#[napi(ts_args_type = "read: (field: number, operation: number) => number")]
pub fn agent_definition_error(callback: Function<'_, FnArgs<(u32, u32)>, f64>) -> Result<u32> {
    definition::first_invalid(|field, operation| callback.apply((), (field as u32, operation as u32).into()))
}

#[napi]
pub fn agent_definition_text_valid(env: Env, units: Uint16ArraySlice<'_>, identifier: bool) -> Result<bool> {
    let units = prepare_typed_array(&env, &units)?;
    Ok(definition::valid_text(&units, identifier))
}

#[napi]
pub fn agent_definition_string_valid(value: Utf16String, identifier: bool) -> bool {
    definition::valid_text(&value, identifier)
}

#[napi]
pub fn agent_marker_check(env: Env, units: Uint16ArraySlice<'_>, test: u32) -> Result<bool> {
    Ok(answer::marker::check(&prepare_typed_array(&env, &units)?, test))
}

#[napi]
pub fn agent_marker_check_text(text: Utf16String, test: u32) -> bool {
    answer::marker::check(&text, test)
}

#[napi]
pub fn agent_marker_project(env: Env, units: Uint16ArraySlice<'_>, mode: u32) -> Result<Uint16Array> {
    Ok(Uint16Array::from(answer::marker::project(
        &prepare_typed_array(&env, &units)?,
        mode,
    )))
}

#[napi]
pub fn agent_marker_project_text(text: Utf16String, mode: u32) -> Uint16Array {
    Uint16Array::from(answer::marker::project(&text, mode))
}

#[napi(ts_args_type = "phase: number, read: (fact: number) => number")]
pub fn agent_answer_directive(phase: u32, callback: FactReader<'_>) -> Result<u32> {
    let phase = answer::AnswerPhase::try_from(phase).map_err(crate::binding_error)?;
    answer::answer_directive(phase, |fact| callback.apply((), fact as u32)).map(|directive| directive as u32)
}

#[napi(ts_args_type = "read: (fact: number) => number")]
pub fn agent_stream_header(callback: FactReader<'_>) -> Result<f64> {
    ai_agent_sdk_core::agent_loop::validation::validate_header(|fact| callback.apply((), fact))
}
