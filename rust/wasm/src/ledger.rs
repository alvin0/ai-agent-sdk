use ai_agent_sdk_core::accounting::policy::{self, Boundary};
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen(js_name = runModelUsagePlan)]
pub fn run_model_usage_plan(policy: &str, incomplete: bool, cumulative_budget: bool) -> u32 {
    policy::model_usage_plan(policy, incomplete, cumulative_budget) as u32
}

#[wasm_bindgen(js_name = runDeliveryPlan)]
pub fn run_delivery_plan(reached: f64, operational: bool, rejected: f64, pending: f64) -> u32 {
    u32::from(policy::delivery_plan(Boundary::from_rank(reached), operational, rejected, pending).encode())
}

#[wasm_bindgen(js_name = runTerminalDelivery)]
pub fn run_terminal_delivery(accepted: bool, durable: bool, audit: bool) -> u32 {
    policy::terminal_delivery(accepted, durable, audit) as u32
}

use ai_agent_sdk_core::accounting::rollup;
use wasm_bindgen::JsError;

#[wasm_bindgen(js_name = mergeUsageCounterRows)]
pub fn merge_usage_counter_rows(rows: &[f64]) -> Result<Box<[f64]>, JsError> {
    rollup::merge_usage_counter_rows(rows)
        .map(|result| Box::new(result) as Box<[f64]>)
        .ok_or_else(|| crate::binding_error("expected two usage counter rows"))
}

#[wasm_bindgen(js_name = usageCoverageDecisions)]
pub fn usage_coverage_decisions() -> Box<[u8]> {
    Box::new(rollup::usage_coverage_decisions())
}

#[wasm_bindgen(js_name = usageCoverageRollup)]
pub fn usage_coverage_rollup(rows: &[f64]) -> Box<[f64]> {
    Box::new(rollup::usage_coverage_rollup(rows))
}

#[wasm_bindgen(js_name = operationStatusRollup)]
pub fn operation_status_rollup(rows: &[u8]) -> Box<[f64]> {
    Box::new(rollup::operation_status_rollup(rows))
}
