use crate::binding_error;
use ai_agent_sdk_core::trace_index::TraceIndex as Index;
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

#[derive(Default)]
#[wasm_bindgen]
pub struct TraceIndex {
    inner: Index<u32>,
}

#[wasm_bindgen]
impl TraceIndex {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn open(&mut self, id: u32, parent: Option<u32>, null_parent: bool) -> Result<u32, JsError> {
        self.inner.open_handle(id, parent, null_parent).map_err(binding_error)
    }

    pub fn latest(&self, id: Option<u32>) -> u32 {
        self.inner.latest_handle(id)
    }
}
