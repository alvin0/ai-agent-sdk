use ai_agent_sdk_core::attempts;
use wasm_bindgen::prelude::wasm_bindgen;

#[derive(Default)]
#[wasm_bindgen]
pub struct ModelAttemptSequence {
    inner: attempts::ModelAttemptSequence,
}

#[wasm_bindgen]
impl ModelAttemptSequence {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[wasm_bindgen]
    pub fn reserve(&mut self) -> f64 {
        self.inner.reserve()
    }

    #[wasm_bindgen(js_name = usageTarget)]
    pub fn usage_target(&self, open_attempts: f64, sole_open_number: f64) -> f64 {
        self.inner.usage_target(open_attempts, sole_open_number)
    }
}

#[wasm_bindgen(js_name = terminalAttemptCoverage)]
pub fn terminal_attempt_coverage(not_sent: bool, complete_and_final: bool, has_counters: bool) -> u32 {
    attempts::terminal_attempt_coverage(not_sent, complete_and_final, has_counters) as u32
}

#[wasm_bindgen(js_name = supplementedAttemptCoverage)]
pub fn supplemented_attempt_coverage(previous: f64, invalid: bool, has_counters: bool) -> f64 {
    attempts::supplemented_attempt_coverage(previous, invalid, has_counters)
}
