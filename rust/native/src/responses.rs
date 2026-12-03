use crate::{binding_error, typed_array::prepare_typed_array};
use ai_agent_sdk_core::wire::responses;
use napi::bindgen_prelude::{Result, Uint8Array, Uint8ArraySlice};
use napi_derive::napi;

#[napi]
pub struct ResponsesStream {
    inner: responses::ResponsesStream,
}

#[napi]
impl ResponsesStream {
    #[napi(constructor)]
    pub fn new(json_output: bool) -> Self {
        Self {
            inner: responses::ResponsesStream::new(json_output),
        }
    }

    #[napi]
    pub fn open(&mut self, kind: u32) -> Result<u32> {
        self.inner.open(kind).map_err(binding_error)
    }

    #[napi]
    pub fn recover_text(&mut self) -> Result<u32> {
        self.inner.recover_text().map_err(binding_error)
    }

    #[napi]
    pub fn reasoning_delta(&mut self, index: u32, flags: u32) -> Result<bool> {
        self.inner.reasoning_delta(index, flags).map_err(binding_error)
    }

    #[napi]
    pub fn reasoning_done(&self, index: u32, flags: u32) -> Result<u32> {
        self.inner.reasoning_done(index, flags).map_err(binding_error)
    }

    #[napi]
    pub fn finish_text(&mut self, nonempty: bool) {
        self.inner.finish_text(nonempty);
    }

    #[napi]
    pub fn complete(&self) -> u32 {
        self.inner.complete()
    }
}

#[napi]
pub fn responses_replay_content(flags: u32) -> u32 {
    responses::replay_content(flags)
}

#[napi]
pub fn responses_replay_summary(flags: u32) -> u32 {
    responses::replay_summary(flags)
}

#[napi]
pub fn responses_uncached_input(input: f64, cache_read: f64, cache_write: f64) -> f64 {
    responses::uncached_input(input, cache_read, cache_write)
}

#[napi]
pub fn responses_output_format(text: bool, supported: bool) -> u32 {
    responses::output_format(text, supported)
}

#[napi]
pub fn responses_request_plan(env: napi::Env, kinds: Uint8ArraySlice<'_>) -> Result<Uint8Array> {
    let kinds = prepare_typed_array(&env, &kinds)?;
    Ok(Uint8Array::from(ai_agent_sdk_core::wire::request_group_plan(&kinds)))
}
