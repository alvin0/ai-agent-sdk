use crate::typed_array::prepare_typed_array;
use ai_agent_sdk_core::history::AssistantToolIdIndex as Index;
use napi::Env;
use napi::bindgen_prelude::{Result, Uint16ArraySlice, Utf16String};
use napi_derive::napi;

#[derive(Default)]
#[napi]
pub struct AssistantToolIdIndex {
    inner: Index,
}

#[napi]
impl AssistantToolIdIndex {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn record(&mut self, env: Env, id: Uint16ArraySlice<'_>, position: f64) -> Result<()> {
        let id = prepare_typed_array(&env, &id)?;
        self.inner.record(&id, position);
        Ok(())
    }

    #[napi]
    pub fn has_at(&self, env: Env, id: Uint16ArraySlice<'_>, position: f64) -> Result<bool> {
        let id = prepare_typed_array(&env, &id)?;
        Ok(self.inner.has_at(&id, position))
    }

    #[napi]
    pub fn record_text(&mut self, id: Utf16String, position: f64) {
        self.inner.record(&id, position);
    }

    #[napi]
    pub fn has_text_at(&self, id: Utf16String, position: f64) -> bool {
        self.inner.has_at(&id, position)
    }
}
