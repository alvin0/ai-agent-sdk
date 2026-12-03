use ai_agent_sdk_core::history::AssistantToolIdIndex as Index;
use wasm_bindgen::prelude::wasm_bindgen;

#[derive(Default)]
#[wasm_bindgen]
pub struct AssistantToolIdIndex {
    inner: Index,
}

#[wasm_bindgen]
impl AssistantToolIdIndex {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record(&mut self, id: &[u16], position: f64) {
        self.inner.record(id, position);
    }

    #[wasm_bindgen(js_name = hasAt)]
    pub fn has_at(&self, id: &[u16], position: f64) -> bool {
        self.inner.has_at(id, position)
    }
}
