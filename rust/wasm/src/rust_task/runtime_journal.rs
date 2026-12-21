use super::{JsError, RustTask, binding_error, sync_effects};
use ai_agent_sdk_core::observability::companion::runtime_journal::Journal;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
pub struct RuntimeJournalState(Journal);

#[wasm_bindgen]
impl RuntimeJournalState {
    #[wasm_bindgen(constructor)]
    pub fn new(options: &str) -> Result<Self, JsError> {
        Journal::new(options).map(Self).map_err(binding_error)
    }

    pub fn policy(&self, operation: &str, input: &str) -> Result<String, JsError> {
        self.0.policy(operation, input).map_err(binding_error)
    }

    pub fn task(&self, operation: String, input: &str) -> Result<RustTask, JsError> {
        self.0
            .task(operation, input, sync_effects(None))
            .map(RustTask)
            .map_err(binding_error)
    }
}
