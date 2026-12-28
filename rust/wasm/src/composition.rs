use ai_agent_sdk_core::composition::{Attempt, Queue};
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

#[wasm_bindgen]
pub struct CompositionQueue(pub(crate) Queue);

#[wasm_bindgen]
impl CompositionQueue {
    #[wasm_bindgen(js_name = captureLocal)]
    pub fn capture_local(&mut self, packet: &str) -> Result<String, JsError> {
        self.0.capture_local(packet).map_err(crate::binding_error)
    }

    #[wasm_bindgen(constructor)]
    pub fn new(limits: &str, retain: bool) -> Result<CompositionQueue, JsError> {
        crate::heap::prepare(0);
        Queue::new_json(limits, retain).map(Self).map_err(crate::binding_error)
    }

    pub fn apply(&mut self, operation: &str, input: &str) -> Result<String, JsError> {
        self.0.apply_json(operation, input).map_err(crate::binding_error)
    }
}

#[wasm_bindgen]
pub struct CompositionAttempt(Attempt);

#[wasm_bindgen]
impl CompositionAttempt {
    #[wasm_bindgen(constructor)]
    pub fn new(input: &str) -> Result<CompositionAttempt, JsError> {
        Attempt::new_json(input).map(Self).map_err(crate::binding_error)
    }

    pub fn apply(&mut self, operation: &str, input: &str) -> Result<String, JsError> {
        self.0.apply_json(operation, input).map_err(crate::binding_error)
    }
}
