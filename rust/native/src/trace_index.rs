use crate::binding_error;
use ai_agent_sdk_core::trace_index::TraceIndex as Index;
use napi_derive::napi;

#[derive(Default)]
#[napi]
pub struct TraceIndex {
    inner: Index<u32>,
}

#[napi]
impl TraceIndex {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn open(&mut self, id: u32, parent: Option<u32>, null_parent: bool) -> Result<u32, napi::Error> {
        self.inner.open_handle(id, parent, null_parent).map_err(binding_error)
    }

    #[napi]
    pub fn latest(&self, id: Option<u32>) -> u32 {
        self.inner.latest_handle(id)
    }
}
