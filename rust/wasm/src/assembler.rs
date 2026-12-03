use crate::binding_error;
use ai_agent_sdk_core::protocol::assembly;
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

#[derive(Default)]
#[wasm_bindgen]
pub struct BlockCloseLedger {
    inner: assembly::BlockCloseLedger,
}

#[wasm_bindgen]
impl BlockCloseLedger {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn commit(&mut self, slot: i32, has_block: bool) -> Result<i32, JsError> {
        self.inner.commit(slot, has_block).map_err(binding_error)
    }
}
