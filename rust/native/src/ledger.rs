use ai_agent_sdk_core::accounting::policy::{self, Boundary};
use napi_derive::napi;

#[napi]
pub fn run_model_usage_plan(policy: String, incomplete: bool, cumulative_budget: bool) -> u32 {
    policy::model_usage_plan(&policy, incomplete, cumulative_budget) as u32
}

#[napi]
pub fn run_delivery_plan(reached: f64, operational: bool, rejected: f64, pending: f64) -> u32 {
    u32::from(policy::delivery_plan(Boundary::from_rank(reached), operational, rejected, pending).encode())
}

#[napi]
pub fn run_terminal_delivery(accepted: bool, durable: bool, audit: bool) -> u32 {
    policy::terminal_delivery(accepted, durable, audit) as u32
}

use crate::{binding_error, typed_array::prepare_typed_array};
use ai_agent_sdk_core::accounting::rollup;
use napi::Env;
use napi::bindgen_prelude::{Float64Array, Float64ArraySlice, Result, Uint8Array, Uint8ArraySlice};

#[napi]
pub fn merge_usage_counter_rows(env: Env, rows: Float64ArraySlice<'_>) -> Result<Float64Array> {
    let rows = prepare_typed_array(&env, &rows)?;
    rollup::merge_usage_counter_rows(&rows)
        .map(Float64Array::from)
        .ok_or_else(|| binding_error("expected two usage counter rows"))
}

#[napi]
pub fn usage_coverage_decisions() -> Uint8Array {
    Uint8Array::from(rollup::usage_coverage_decisions())
}

#[napi]
pub fn usage_coverage_rollup(env: Env, rows: Float64ArraySlice<'_>) -> Result<Float64Array> {
    let rows = prepare_typed_array(&env, &rows)?;
    Ok(Float64Array::from(rollup::usage_coverage_rollup(&rows)))
}

#[napi]
pub fn operation_status_rollup(env: Env, rows: Uint8ArraySlice<'_>) -> Result<Float64Array> {
    let rows = prepare_typed_array(&env, &rows)?;
    Ok(Float64Array::from(rollup::operation_status_rollup(&rows)))
}
