use crate::{binding_error, typed_array::prepare_typed_array};
use ai_agent_sdk_core::trace_index::TraceIndex as Index;
use napi::Env;
use napi::bindgen_prelude::{Result, Uint16ArraySlice, Utf16String};
use napi_derive::napi;

#[derive(Default)]
#[napi]
pub struct TraceIndex {
    inner: Index,
}

#[napi]
impl TraceIndex {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn open(&mut self, env: Env, id: Uint16ArraySlice<'_>, parent: Uint16ArraySlice<'_>) -> Result<u32> {
        let id = prepare_typed_array(&env, &id)?;
        let parent = prepare_typed_array(&env, &parent)?;
        self.inner
            .open(&id, (!parent.is_empty()).then_some(&*parent))
            .map_err(binding_error)
    }

    #[napi]
    pub fn latest(&self, env: Env, id: Uint16ArraySlice<'_>) -> Result<u32> {
        let id = prepare_typed_array(&env, &id)?;
        Ok(self.inner.latest(&id))
    }

    #[napi]
    pub fn open_text(&mut self, id: Utf16String, parent: Option<Utf16String>) -> Result<u32> {
        self.inner.open(&id, parent.as_deref()).map_err(binding_error)
    }

    #[napi]
    pub fn latest_text(&self, id: Utf16String) -> u32 {
        self.inner.latest(&id)
    }
}
