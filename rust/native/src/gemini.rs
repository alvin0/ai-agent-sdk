use crate::typed_array::prepare_typed_array;
use ai_agent_sdk_core::wire::gemini::{GeminiStream as Driver, delta_action, replay_action, step_kind};
use napi::bindgen_prelude::{Result, Uint8Array, Uint8ArraySlice};
use napi_derive::napi;

#[derive(Default)]
#[napi]
pub struct GeminiStream {
    inner: Driver,
}

#[napi]
impl GeminiStream {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn next_index(&mut self) -> f64 {
        self.inner.next_index()
    }

    #[napi]
    pub fn observe_tool_call(&mut self) {
        self.inner.observe_tool_call();
    }

    #[napi]
    pub fn finish(&self, status: String) -> u32 {
        self.inner.finish(&status)
    }

    #[napi]
    pub fn get_number(&self, key: f64) -> f64 {
        self.inner.get(key, false)
    }

    #[napi]
    pub fn get_other(&self, handle: f64) -> f64 {
        self.inner.get(handle, true)
    }

    #[napi]
    pub fn open_number(&mut self, key: f64, index: f64) {
        self.inner.open(key, index, false);
    }

    #[napi]
    pub fn open_other(&mut self, handle: f64, index: f64) {
        self.inner.open(handle, index, true);
    }

    #[napi]
    pub fn close_number(&mut self, key: f64) {
        self.inner.close(key, false);
    }

    #[napi]
    pub fn close_other(&mut self, handle: f64) {
        self.inner.close(handle, true);
    }

    #[napi]
    pub fn free(&mut self) {
        self.inner = Driver::default();
    }
}

#[napi]
pub fn gemini_step_kind(kind: String) -> u32 {
    step_kind(&kind)
}

#[napi]
pub fn gemini_delta_action(kind: u32, delta: String) -> u32 {
    delta_action(kind, &delta)
}

#[napi]
pub fn gemini_replay_action(assistant: bool, block: String) -> u32 {
    replay_action(assistant, &block)
}

#[napi]
pub fn gemini_request_plan(env: napi::Env, kinds: Uint8ArraySlice<'_>) -> Result<Uint8Array> {
    let kinds = prepare_typed_array(&env, &kinds)?;
    Ok(Uint8Array::from(ai_agent_sdk_core::wire::request_group_plan(&kinds)))
}
