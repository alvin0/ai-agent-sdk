use crate::{binding_error, typed_array::prepare_typed_array};
use ai_agent_sdk_core::{accounting, permission, protocol, repetition, tool_output};
use napi::Env;
use napi::bindgen_prelude::{
    Float64Array, Float64ArraySlice, Result, Uint8Array, Uint8ArraySlice, Uint16ArraySlice, Uint32Array,
    Uint32ArraySlice, Utf16String,
};
use napi_derive::napi;

#[napi]
pub fn pre_tool_policy(kind: String) -> u32 {
    permission::pre_tool_policy(&kind) as u32
}

#[napi]
pub fn approval_policy(answer: String) -> u32 {
    permission::approval_policy(&answer) as u32
}

#[napi]
pub fn post_tool_policy(kind: String) -> u32 {
    permission::post_tool_policy(&kind) as u32
}

#[napi]
pub fn validate_usage_counters(env: Env, counters: Float64ArraySlice<'_>, normalize: bool) -> Result<Float64Array> {
    let counters = prepare_typed_array(&env, &counters)?;
    Ok(Float64Array::from(accounting::validate_usage_counters(
        &counters, normalize,
    )))
}

#[napi]
pub fn add_usage_counter_sets(env: Env, counters: Float64ArraySlice<'_>) -> Result<Float64Array> {
    let counters = prepare_typed_array(&env, &counters)?;
    Ok(Float64Array::from(accounting::add_usage_counter_sets(&counters)))
}

#[napi]
pub fn sum_budget_buckets(env: Env, counters: Float64ArraySlice<'_>) -> Result<f64> {
    let counters = prepare_typed_array(&env, &counters)?;
    Ok(accounting::sum_budget_buckets(&counters))
}

#[napi]
pub fn project_stream_blocks(env: Env, kinds: Uint8ArraySlice<'_>, projection: f64) -> Result<Uint8Array> {
    use protocol::blocks::{BlockProjection, project_stream_blocks};
    let projection = BlockProjection::try_from(projection).map_err(binding_error)?;
    let kinds = prepare_typed_array(&env, &kinds)?;
    Ok(Uint8Array::from(project_stream_blocks(&kinds, projection)))
}

#[napi]
pub fn tool_argument_fingerprint(env: Env, units: Uint16ArraySlice<'_>) -> Result<String> {
    let units = prepare_typed_array(&env, &units)?;
    Ok(repetition::tool_argument_fingerprint(&units))
}

#[napi]
pub fn tool_argument_fingerprint_text(value: Utf16String) -> String {
    repetition::tool_argument_fingerprint(&value)
}

#[napi]
pub fn tool_text_window(env: Env, units: Uint16ArraySlice<'_>, max_tokens: f64) -> Result<Uint32Array> {
    let units = prepare_typed_array(&env, &units)?;
    Ok(encode_text_window(&units, max_tokens))
}

#[napi]
pub fn tool_text_window_text(value: Utf16String, max_tokens: f64) -> Uint32Array {
    encode_text_window(&value, max_tokens)
}

fn encode_text_window(units: &[u16], max_tokens: f64) -> Uint32Array {
    let values = tool_output::tool_text_window(units, max_tokens)
        .map_or_else(Vec::new, |window| vec![window.head_end, window.tail_start]);
    Uint32Array::from(values)
}

#[napi]
pub fn project_tool_repeats(env: Env, keys: Uint32ArraySlice<'_>, previous_count: f64) -> Result<Float64Array> {
    let keys = prepare_typed_array(&env, &keys)?;
    Ok(Float64Array::from(repetition::project_tool_repeats(
        &keys,
        previous_count,
    )))
}

#[napi]
pub fn repeated_tool_suffix_cycle(env: Env, steps: Uint32ArraySlice<'_>, max_period: f64) -> Result<Uint32Array> {
    let steps = prepare_typed_array(&env, &steps)?;
    let values = repetition::repeated_tool_suffix_cycle(&steps, max_period)
        .map_or_else(Vec::new, |cycle| vec![cycle.period, cycle.repetitions]);
    Ok(Uint32Array::from(values))
}

#[napi]
pub fn fold_usage_budget(current: f64, attempts: f64, logical: f64) -> f64 {
    accounting::fold_usage_budget(current, attempts, logical)
}
