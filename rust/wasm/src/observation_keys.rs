use ai_agent_sdk_core::observation_keys;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen(js_name = observationKeyFlags)]
pub fn observation_key_flags(key: &str) -> u32 {
    observation_keys::observation_key_flags(key)
}
