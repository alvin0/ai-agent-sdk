use ai_agent_sdk_core::observation_keys;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen(js_name = observationKeyFlags)]
pub fn observation_key_flags(key: &str) -> u32 {
    observation_keys::observation_key_flags(key)
}

#[wasm_bindgen(js_name = redactObservationText)]
pub fn redact_observation_text(value: &[u16]) -> Vec<u16> {
    observation_keys::redact_inline_secrets(value).unwrap_or_default()
}

#[wasm_bindgen]
pub struct ObservationRedactionScanner {
    inner: observation_keys::ObservationRedactionScanner,
}

#[wasm_bindgen]
impl ObservationRedactionScanner {
    #[wasm_bindgen(constructor)]
    pub fn new(named: bool) -> Self {
        Self {
            inner: observation_keys::ObservationRedactionScanner::new(named),
        }
    }

    pub fn scan(&mut self, chunk: &[u16], final_window: bool) -> Vec<f64> {
        self.inner.scan(chunk, final_window)
    }
}
