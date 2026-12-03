use crate::binding_error;
use ai_agent_sdk_core::trace_index::TraceIndex as Index;
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

#[derive(Default)]
#[wasm_bindgen]
pub struct TraceIndex {
    inner: Index,
}

#[wasm_bindgen]
impl TraceIndex {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn open(&mut self, id: &[u16], parent: &[u16]) -> Result<u32, JsError> {
        self.inner
            .open(id, (!parent.is_empty()).then_some(parent))
            .map_err(binding_error)
    }

    pub fn latest(&self, id: &[u16]) -> u32 {
        self.inner.latest(id)
    }
}
