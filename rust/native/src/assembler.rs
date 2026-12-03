use crate::binding_error;
use ai_agent_sdk_core::protocol::assembly;
use napi::bindgen_prelude::Result;
use napi_derive::napi;

#[derive(Default)]
#[napi]
pub struct BlockCloseLedger {
    inner: assembly::BlockCloseLedger,
}

#[napi]
impl BlockCloseLedger {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn commit(&mut self, slot: i32, has_block: bool) -> Result<i32> {
        self.inner.commit(slot, has_block).map_err(binding_error)
    }
}
