use crate::binding_error;
use ai_agent_sdk_core::http::SseDecoder;
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

#[wasm_bindgen]
pub struct ProviderSseDecoder(SseDecoder);

#[wasm_bindgen]
impl ProviderSseDecoder {
    #[wasm_bindgen(constructor)]
    pub fn new(limits: &str) -> Result<Self, JsError> {
        SseDecoder::from_json(limits).map(Self).map_err(binding_error)
    }

    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<u8>, JsError> {
        self.0.push(bytes).map_err(binding_error)
    }

    pub fn finish(&mut self) -> Result<Vec<u8>, JsError> {
        self.0.finish().map_err(binding_error)
    }
}

#[wasm_bindgen(js_name = providerSseChunk)]
pub fn provider_sse_chunk(bytes: &[u8], state: &str) -> Result<Vec<u8>, JsError> {
    SseDecoder::read_packet(state, bytes).map_err(binding_error)
}
