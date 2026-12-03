use ai_agent_sdk_core::history::{HistoryIndex as Index, validate_history_metadata as validate};
use wasm_bindgen::prelude::wasm_bindgen;

#[derive(Default)]
#[wasm_bindgen]
pub struct HistoryIndex {
    inner: Index,
}

#[wasm_bindgen]
impl HistoryIndex {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn fork(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }

    #[wasm_bindgen(js_name = compactionGuard)]
    pub fn compaction_guard(&self, id: &[u16], action: u32) -> u32 {
        self.inner.compaction_guard(id, action)
    }

    #[wasm_bindgen(js_name = recordCompaction)]
    pub fn record_compaction(&mut self, id: &[u16], action: u32) {
        self.inner.record_compaction(id, action);
    }

    #[wasm_bindgen(js_name = compactionOutcome)]
    pub fn compaction_outcome(&self, id: &[u16], flags: u32) -> u32 {
        self.inner.compaction_outcome(id, flags)
    }

    #[wasm_bindgen(js_name = firstInvisible)]
    pub fn first_invisible(&self, targets: &[u32], skip_zero: bool) -> f64 {
        self.inner.first_invisible(targets, skip_zero)
    }

    #[wasm_bindgen(js_name = hasVisibleInRange)]
    pub fn has_visible_in_range(&self, from: u32, to: u32) -> bool {
        self.inner.has_visible_in_range(from, to)
    }

    #[wasm_bindgen(js_name = removeRange)]
    pub fn remove_range(&mut self, from: u32, to: u32) {
        self.inner.remove_range(from, to);
    }

    #[wasm_bindgen(js_name = removeTargets)]
    pub fn remove_targets(&mut self, targets: &[u32]) {
        self.inner.remove_targets(targets);
    }

    #[wasm_bindgen(js_name = recordMessage)]
    pub fn record_message(&mut self, seq: u32) {
        self.inner.record_message(seq);
    }
}

#[wasm_bindgen(js_name = validateHistoryMetadata)]
pub fn validate_history_metadata(phase: u32, facts: &[f64]) -> Result<u32, wasm_bindgen::JsError> {
    validate(phase, facts).map_err(|error| wasm_bindgen::JsError::new(&error.to_string()))
}
