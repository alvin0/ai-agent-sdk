use crate::binding_error;
use ai_agent_sdk_core::http::SseDecoder;
use napi::{
    Env,
    bindgen_prelude::{Result, Uint8Array, Uint8ArraySlice, Unknown},
};
use napi_derive::napi;
use std::cell::RefCell;

#[napi]
pub struct ProviderSseDecoder {
    decoder: RefCell<SseDecoder>,
}

#[napi]
impl ProviderSseDecoder {
    #[napi(constructor)]
    pub fn new(limits: String) -> Result<Self> {
        SseDecoder::from_json(&limits)
            .map(|decoder| Self {
                decoder: RefCell::new(decoder),
            })
            .map_err(binding_error)
    }

    #[napi]
    pub fn push(&self, env: Env, bytes: Uint8ArraySlice<'_>) -> Result<Unknown<'static>> {
        crate::js_glue::push_sse_chunk(env, bytes, |bytes| {
            self.decoder
                .try_borrow_mut()
                .map_err(binding_error)?
                .push(bytes)
                .map_err(binding_error)
        })
    }

    #[napi]
    pub fn finish(&self) -> Result<Uint8Array> {
        self.decoder
            .try_borrow_mut()
            .map_err(binding_error)?
            .finish()
            .map(Uint8Array::from)
            .map_err(binding_error)
    }
}

#[napi]
pub fn provider_sse_chunk(env: Env, bytes: Uint8ArraySlice<'_>, state: String) -> Result<Unknown<'static>> {
    crate::js_glue::push_sse_chunk(env, bytes, |input| {
        SseDecoder::read_packet(&state, input).map_err(binding_error)
    })
}
