use ai_agent_sdk_core::turn_config;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen(js_name = validateTurnBoundFacts)]
pub fn validate_turn_bound_facts(facts: &[f64], overflow: &str, exhausted: &str) -> u32 {
    turn_config::validate_turn_bound_facts(facts, overflow, exhausted)
}
